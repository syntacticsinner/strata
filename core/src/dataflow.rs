//! Data-flow analysis over per-function control-flow graphs.
//!
//! This is the first increment of roadmap item 1.7. It provides:
//!
//! - A language-agnostic CFG representation (`FunctionGraph`) that
//!   frontends produce from function bodies
//! - Data-flow analyses: `reaching_definitions`, `liveness`,
//!   `dead_stores`, `use_def_chains`, `available_variables`,
//!   `available_definitions`, `constant_propagation`,
//!   `interval_analysis`, and `branch_pruning`
//!
//! The CFG is a standard basic-block graph: each block holds an ordered
//! list of statements, each statement records variable uses (observed
//! *before* the statement's definitions take effect) and variable
//! definitions. Frontends are responsible for lowering control flow
//! (`if`/`else`, loops, `match`, early returns) into blocks and edges;
//! constructs a frontend cannot model are simply absent, which the
//! analysis reports through its provenance assumptions.
//!
//! Variable identity is by name only. This is a deliberate
//! simplification for the vertical slice: shadowing is handled
//! correctly by the kill semantics (a later definition of the same
//! name kills earlier ones), but two distinct variables that happen to
//! share a name in different scopes are conflated. Field accesses,
//! type names, and other non-local bindings are the frontend's
//! responsibility to exclude when emitting uses.
//!
//! ## Identity and positions (roadmap 2D/D2)
//!
//! - Function identity: [`FunctionGraph::function_id`] carries the
//!   canonical `function:{file}::{entity}` id for real callables;
//!   [`FunctionGraph::deferred`] marks entity-less contexts (closures,
//!   lambdas, async blocks, function literals) structurally.
//! - Statement identity is positional and stable within one lowering:
//!   `(block index, statement index)` locates a statement, and each
//!   statement's `uses`/`expr_uses`/`defs`/`calls`/`returns` vectors
//!   are source-ordered. Consumers needing finer keys — e.g. the
//!   interprocedural constant-propagation seeds — use
//!   `(block, statement, def)` positions because lowerings clone
//!   `Definition`s into branch leaves.
//! - [`DefId`] identifies a definition *site* within a function —
//!   unique per graph, assigned by the frontend, and shared by cloned
//!   copies of the same site. It is not a cross-run stable key;
//!   [`SourcePos`] is the portable position key (call-graph edges
//!   match [`CallRecord`]s by position).
//! - Variable identity remains name-based (see above); scoped variable
//!   identity is open roadmap work.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::fact_store::DefSite;

/// Names of the data-flow analyses, matching the `--analysis` values of
/// `strata dataflow` and the `dataflow.<name>` entries allowed in
/// `[analysis] enabled`.
pub const ANALYSES: &[&str] = &[
    "reaching-definitions",
    "liveness",
    "dead-stores",
    "use-def-chains",
    "available-variables",
    "available-definitions",
    "constant-propagation",
    "available-expressions",
    "unused-variables",
    "unreachable-blocks",
    "branch-pruning",
    "interval-analysis",
    "taint-analysis",
    "null-analysis",
    "maybe-null-analysis",
    "option-none-analysis",
    "maybe-option-none-analysis",
    "result-err-analysis",
    "maybe-result-err-analysis",
    "interprocedural-summaries",
    "effect-analysis",
    "uninitialized-uses",
    "induction-bounds",
    "induction-exit",
    "trip-count",
    "error-path",
];

/// A source position: zero-based row and column.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourcePos {
    pub row: usize,
    pub col: usize,
}

/// A unique identifier for a definition site within a function.
/// Frontends assign these; they only need to be unique per function.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefId(pub usize);

/// A compile-time constant a definition may assign.
///
/// Frontends populate [`Definition::value`] only for right-hand sides
/// they can summarize syntactically: literals become
/// [`DefValue::Const`], bare identifier references become
/// [`DefValue::Var`] (enabling copy propagation), and everything else
/// is `None`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConstValue {
    /// Integer literal.
    Int(i64),
    /// Boolean literal.
    Bool(bool),
    /// String/character literal (quotes stripped, escapes unprocessed).
    Str(String),
    /// Null literal (`None`/`null`/`nil`/`NULL`/`nullptr`). Recorded by
    /// frontends with a null literal; treated as falsy by branch
    /// pruning and as non-integer by interval analysis.
    Null,
    /// `undefined` literal (JavaScript/TypeScript only). Behaves like
    /// [`ConstValue::Null`] in every analysis — falsy, nullish, non-
    /// integer — but stays distinct so summaries and facts can tell
    /// `undefined` from `null` (roadmap 2D/D6 null-vs-undefined
    /// distinction).
    Undefined,
}

impl ConstValue {
    /// Whether the value is a null-ish literal (`null`-family or
    /// `undefined`) for nullness analyses and falsy checks.
    pub fn is_nullish(&self) -> bool {
        matches!(self, ConstValue::Null | ConstValue::Undefined)
    }
}

impl std::fmt::Display for ConstValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConstValue::Int(i) => write!(f, "{i}"),
            ConstValue::Bool(b) => write!(f, "{b}"),
            ConstValue::Str(s) => write!(f, "{s:?}"),
            ConstValue::Null => write!(f, "null"),
            ConstValue::Undefined => write!(f, "undefined"),
        }
    }
}

/// A variant constructor a definition may bind (`None`, `Some(_)`,
/// `Option::None`, ...), recorded by frontends that can summarize
/// enum variant constructors syntactically (capability X12 first
/// slice — see `docs/decisions/option-state-analysis.md`). The enum
/// path is kept as spelled; consumers normalize it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VariantValue {
    /// Spelled enum path (`Option`, `std::option::Option`, ...).
    #[serde(rename = "enum")]
    pub enum_: String,
    /// Variant name (`None`, `Some`, `Ok`, ...).
    pub variant: String,
}

/// The summarized right-hand side of a definition, when the frontend
/// could determine it syntactically.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum DefValue {
    /// The definition assigns a literal constant.
    Const(ConstValue),
    /// The definition copies another variable (`x = y`).
    Var(String),
    /// The definition binds an enum variant constructor
    /// (`x = None`, `x = Some(_)`). Treated as unmodeled by every
    /// analysis except the variant-state analyses.
    Variant(VariantValue),
    /// The definition assigns a simple expression over constants and
    /// variable references (arithmetic, comparisons, logical
    /// operators) that the frontend could summarize syntactically.
    /// Evaluated against the incoming environment during constant
    /// propagation; unevaluable subexpressions make the definition
    /// `Overdefined`.
    Expr(Expr),
}

/// A simple expression tree recorded in [`DefValue::Expr`]. Leaves
/// are constants or variable references; internal nodes are unary or
/// binary operators over them. Only pure operators are represented —
/// calls, indexing, field access, and anything else stays `None` at
/// the [`DefValue`] level.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Expr {
    /// Literal constant.
    Const(ConstValue),
    /// Variable reference (evaluated against the environment).
    Var(String),
    /// Enum variant constructor leaf (`None`, `Some(_)`). Never a
    /// compile-time constant: [`Expr::eval`] returns `None` and every
    /// consumer treats it as non-constant.
    Variant(VariantValue),
    /// Unary operator application.
    Unary {
        /// The operator.
        op: UnOp,
        /// Operand.
        expr: Box<Expr>,
    },
    /// Binary operator application.
    Binary {
        /// The operator.
        op: BinOp,
        /// Left operand.
        lhs: Box<Expr>,
        /// Right operand.
        rhs: Box<Expr>,
    },
}

/// Unary operators supported in [`Expr`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnOp {
    /// Arithmetic negation (`-x`).
    Neg,
    /// Logical/bitwise not (`!x`, `not x`).
    Not,
}

/// Binary operators supported in [`Expr`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BinOp {
    /// `+`.
    Add,
    /// `-`.
    Sub,
    /// `*`.
    Mul,
    /// `/` (integer division; division by zero is unevaluable).
    Div,
    /// `%` (remainder; division by zero is unevaluable).
    Rem,
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
    /// `&&` / `and`.
    And,
    /// `||` / `or`.
    Or,
}

impl Expr {
    /// Evaluate the expression against a constant-propagation
    /// environment. Returns `None` when any leaf is not a known
    /// constant on this path or an operator cannot be applied
    /// (type mismatch, division by zero, overflow).
    pub(crate) fn eval(&self, env: &HashMap<String, ConstLat>) -> Option<ConstValue> {
        match self {
            Expr::Const(c) => Some(c.clone()),
            Expr::Variant(_) => None,
            Expr::Var(u) => match env.get(u) {
                Some(ConstLat::Const(c)) => Some(c.clone()),
                _ => None,
            },
            Expr::Unary { op, expr } => {
                let v = expr.eval(env)?;
                match (op, v) {
                    (UnOp::Neg, ConstValue::Int(i)) => i.checked_neg().map(ConstValue::Int),
                    (UnOp::Not, ConstValue::Bool(b)) => Some(ConstValue::Bool(!b)),
                    // C/JS-style truthiness: `!` on an integer yields a
                    // boolean (`!0` is true). Rust `!` only reaches
                    // here on bools, so this cannot mis-fold Rust code.
                    (UnOp::Not, ConstValue::Int(i)) => Some(ConstValue::Bool(i == 0)),
                    // Null-ish literals are falsy in every language
                    // that records them (`not None`, `!null`, `!nil`,
                    // `!undefined`-equivalents).
                    (UnOp::Not, v) if v.is_nullish() => Some(ConstValue::Bool(true)),
                    _ => None,
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let l = lhs.eval(env)?;
                let r = rhs.eval(env)?;
                eval_binop(*op, l, r)
            }
        }
    }
}

/// Apply a binary operator to two constant values. Integer arithmetic
/// uses checked operations (overflow → `None`); comparisons on
/// integers produce booleans; `==`/`!=` also work on strings;
/// ordering comparisons require integers; `&&`/`||` require booleans.
fn eval_binop(op: BinOp, l: ConstValue, r: ConstValue) -> Option<ConstValue> {
    use ConstValue::*;
    match (op, &l, &r) {
        (BinOp::Add, Int(a), Int(b)) => a.checked_add(*b).map(Int),
        (BinOp::Sub, Int(a), Int(b)) => a.checked_sub(*b).map(Int),
        (BinOp::Mul, Int(a), Int(b)) => a.checked_mul(*b).map(Int),
        (BinOp::Div, Int(a), Int(b)) => {
            if *b == 0 {
                None
            } else {
                a.checked_div(*b).map(Int)
            }
        }
        (BinOp::Rem, Int(a), Int(b)) => {
            if *b == 0 {
                None
            } else {
                a.checked_rem(*b).map(Int)
            }
        }
        (BinOp::Eq, a, b) => Some(Bool(a == b)),
        (BinOp::Ne, a, b) => Some(Bool(a != b)),
        (BinOp::Lt, Int(a), Int(b)) => Some(Bool(a < b)),
        (BinOp::Le, Int(a), Int(b)) => Some(Bool(a <= b)),
        (BinOp::Gt, Int(a), Int(b)) => Some(Bool(a > b)),
        (BinOp::Ge, Int(a), Int(b)) => Some(Bool(a >= b)),
        (BinOp::And, Bool(a), Bool(b)) => Some(Bool(*a && *b)),
        (BinOp::Or, Bool(a), Bool(b)) => Some(Bool(*a || *b)),
        _ => None,
    }
}

impl std::fmt::Display for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Expr::Const(c) => write!(f, "{c}"),
            Expr::Var(v) => write!(f, "{v}"),
            Expr::Variant(v) => write!(f, "{}::{}", v.enum_, v.variant),
            Expr::Unary { op, expr } => {
                let sym = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                };
                write!(f, "{sym}{expr}")
            }
            Expr::Binary { op, lhs, rhs } => {
                let sym = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Rem => "%",
                    BinOp::Eq => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                };
                write!(f, "{lhs} {sym} {rhs}")
            }
        }
    }
}

/// A variable definition at a program point.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub id: DefId,
    /// Variable name being defined.
    pub variable: String,
    /// Where the definition occurs.
    pub pos: SourcePos,
    /// Summarized assigned value, when the frontend could determine it
    /// (`let x = 5` → `Const(Int(5))`, `x = y` → `Var("y")`). `None`
    /// means "assigned something not summarizable" — parameters,
    /// destructuring bindings, call results, and arithmetic all land
    /// here.
    pub value: Option<DefValue>,
    /// `true` when this definition's right-hand side is exactly one
    /// call expression (parentheses unwrapped) — the `x = f()` shape.
    /// Set structurally by each lowering at the assignment site
    /// (AUDIT-DF-006); the interprocedural constant-propagation
    /// consumer seeds call results only for flagged defs, so wrapped
    /// calls (`-f()`, `f() as T`, `f()?`) never inherit the callee's
    /// raw return constant.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rhs_is_call: bool,
    /// `true` when the definition binds the name without assigning a
    /// value — C/C++/Java `int x;`-style declarations. Such defs
    /// still count for liveness, dead-store, and unused-variable
    /// detection, but they do not satisfy definite-assignment: they
    /// kill incoming reaching definitions of the variable yet
    /// contribute none of their own, and they are excluded from the
    /// must-assigned sets used by [`uninitialized_uses`]. Languages
    /// that default-initialize declarations (Go `var x int`, JS/TS
    /// `let x;` → `undefined`) leave this false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub uninitialized: bool,
}

/// A variable use at a program point.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VariableUse {
    /// Variable name being used.
    pub variable: String,
    /// Where the use occurs.
    pub pos: SourcePos,
}

/// A compound expression read at a program point — the use-side
/// counterpart of the [`Expr`] trees recorded in
/// [`Definition::value`]. Frontends record these for expression
/// positions other than definition right-hand sides (conditions,
/// call arguments, member targets, ...) so `available_expressions`
/// can report per-use-site availability (roadmap 2.2
/// expression-use recording).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ExprUse {
    /// The expression read. Always a `Unary`/`Binary` tree — trivial
    /// constants and bare variable references are already covered by
    /// [`VariableUse`].
    pub expr: Expr,
    /// Where the use occurs.
    pub pos: SourcePos,
}

/// A call expression evaluated by a statement, recorded for
/// interprocedural summaries (roadmap 2D/D4). Populated by frontend
/// CFG lowerings; consumers match records to call-graph edges by
/// [`CallRecord::pos`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CallRecord {
    /// Callee as written at the call site (`foo`, `a::b::c`,
    /// `recv.name`, `Type::method`, ...). Informational — resolution
    /// is the call graph's job.
    pub callee: String,
    /// `true` for receiver calls (`recv.f(...)`) where `args`
    /// excludes the receiver; the receiver expression is in
    /// [`CallRecord::receiver`].
    pub method: bool,
    /// Receiver expression for method calls, summarized like an
    /// argument (`Expr::Var("x")` for `x.f()`).
    pub receiver: Option<Expr>,
    /// Argument expressions in source order. Entries are `None` for
    /// arguments the frontend could not summarize (nested calls,
    /// member access, ...); positions are preserved so arguments
    /// align with callee parameters.
    pub args: Vec<Option<Expr>>,
    /// Source position of the call expression (matches the position
    /// basis used by call-graph edges).
    pub pos: SourcePos,
}

/// A `return` operand (or function body tail expression) summarized
/// for interprocedural constant summaries (roadmap 2D/D4).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ReturnValue {
    /// Summarized operand expression; `None` when the operand could
    /// not be summarized — consumers must treat `None` as "not a
    /// known constant" (see [`ReturnValue::unit`]).
    pub expr: Option<Expr>,
    /// `true` when this exit yields no value at all (bare `return`,
    /// `return;`, C#/Java-style void exits). Distinguishes unit
    /// exits from exits whose value exists but could not be
    /// summarized — the latter poison the return cell rather than
    /// counting as `Unit`.
    #[serde(default)]
    pub unit: bool,
    /// Source position of the return/tail expression.
    pub pos: SourcePos,
}

/// One statement inside a basic block.
///
/// Uses are observed before the statement's definitions take effect,
/// which correctly models statements like `x = x + 1` and
/// `let x = x.trim()` (RHS evaluated before the new binding exists).
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Statement {
    pub uses: Vec<VariableUse>,
    /// Compound expressions read by this statement, observed before
    /// its definitions take effect (same ordering as `uses`).
    #[serde(default)]
    pub expr_uses: Vec<ExprUse>,
    /// Call expressions evaluated by this statement, in source order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<CallRecord>,
    /// Return operands leaving the function at this statement
    /// (explicit `return`s and body tail expressions), for
    /// interprocedural summaries. The operand expression is
    /// evaluated against the environment *before* this statement's
    /// definitions take effect.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub returns: Vec<ReturnValue>,
    pub defs: Vec<Definition>,
}

/// A basic block: an ordered statement list plus successor edges.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct BasicBlock {
    /// Block index into `FunctionGraph::blocks`.
    pub id: usize,
    pub statements: Vec<Statement>,
    /// Successor block indices.
    pub successors: Vec<usize>,
}

/// A conditional CFG edge annotated by the frontend: taking the edge
/// from block `from` to block `to` requires `guard` to evaluate true
/// (roadmap 2.2 branch guards). The complementary edge carries the
/// negated guard, so a statically-known condition makes exactly one of
/// the pair prunable.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BranchGuard {
    /// Source block of the conditional edge.
    pub from: usize,
    /// Destination block of the conditional edge.
    pub to: usize,
    /// Guard expression that must hold to take this edge.
    pub guard: Expr,
}

/// One panic-method call site folded into an [`ErrorEdge`] (X9
/// variant-state suppression slice).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PanicCall {
    /// Method name as spelled (`unwrap`, `expect`, `unwrap_err`,
    /// `expect_err`).
    pub method: String,
    /// Receiver variable when the receiver expression is a plain
    /// identifier; `None` for receivers the frontend could not name
    /// (`foo().unwrap()`, `self.x.unwrap()`, ...), which are never
    /// suppression candidates.
    pub receiver: Option<String>,
    /// Source position of the call, when the frontend records one.
    /// Suppression folds same-block definitions that textually
    /// precede the call into the entry variant environment, so
    /// `let x = Some(..); x.unwrap()` in one block can suppress;
    /// `None` (older payloads) falls back to the conservative
    /// any-definition rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<SourcePos>,
}

/// A CFG edge taken on the error/exception path (capability X9 first
/// slice): traversing `from -> to` corresponds to the operation
/// failing — Rust `?` early return, C++ `throw`→`catch`, Python
/// `raise`→`except`, Java exception edges, etc. Parallel to
/// [`BranchGuard`]: successor lists stay untyped so existing analyses
/// are unaffected; consumers opt in via `FunctionGraph::error_edges`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ErrorEdge {
    /// Source block of the error-path edge.
    pub from: usize,
    /// Destination block reached when the operation fails.
    pub to: usize,
    /// `Some` when every contribution to this edge is a recorded
    /// [`PanicCall`] — i.e. the edge exists solely because of
    /// panic-method calls and may be suppressed when variant state
    /// proves every call safe. `None` for producers that cannot be
    /// suppressed (`?` early returns, catch-handler edges,
    /// assert/diverging macros), which also conservatively covers
    /// blocks where panic calls mix with other producers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panic_calls: Option<Vec<PanicCall>>,
}

/// CFG block ids delimiting a recorded loop's region (X10 consumer
/// slice): `header` is the block whose exit environment evaluates the
/// range bounds once, `body` is the pattern-binding block, `latch` is
/// the back-edge block, and `exit` is the post-loop continuation.
/// Consumers compute the loop body as blocks forward-reachable from
/// `body` that can reach `latch`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopRegion {
    pub header: usize,
    pub body: usize,
    pub latch: usize,
    pub exit: usize,
}

/// Loop induction bounds recorded by a lowering (capability X10
/// first slice): a canonical `for <var> in <start>..<end>`-style
/// loop whose range iterable the frontend recognized syntactically.
/// Parallel to [`ErrorEdge`]: the CFG itself stays unchanged; a
/// future interval/trip-count consumer reads these annotations
/// instead of re-deriving loop structure per frontend.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LoopInduction {
    /// Induction variable name (the `for` pattern identifier).
    pub var: String,
    /// Range start expression summary (`None` for `..end`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Expr>,
    /// Range end expression summary (`None` for `start..`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Expr>,
    /// `true` for inclusive ranges (`..=`/`...`) — or, for
    /// descending loops, `>=`-style end comparisons.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inclusive: bool,
    /// `true` when the induction variable decreases toward `end`
    /// (`for (i = n; i > 0; i--)`, `while i > 0 { i -= 1 }`).
    /// `start` then bounds the variable's *upper* side and `end`
    /// its *lower* side; ascending loops leave this `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub descending: bool,
    /// Constant step magnitude recorded by the producer when the
    /// loop's step is not recoverable from the region's update def
    /// (Python `range(start, stop, step)` bindings and Rust `for`
    /// pattern bindings carry no spelled-out `var <op> e` value).
    /// Comparison-based producers leave this `None` — consumers
    /// extract the step from the region def via [`induction_step`].
    /// Always positive; direction comes from `descending`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
    /// Source position of the loop for evidence links.
    pub pos: SourcePos,
    /// CFG block ids delimiting the loop region, stamped by the
    /// lowering once the loop's blocks exist. `None` on payloads
    /// recorded before the consumer slice — analyses skip those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<LoopRegion>,
}

/// A variant-state refinement recorded by a lowering at the entry of
/// a dedicated arm/body block (capability X12 `match`/`if let`
/// narrowing slice): every path into `block` passed a pattern test
/// that pins `variable` to `variant`. Parallel to
/// [`BranchGuard`]/[`ErrorEdge`]: consumers apply it as an entry
/// definition — target-variant bindings join the environment, other
/// variant bindings remove the variable. Only sound on blocks the
/// lowering dedicates to a single arm/body entry; `#[serde(default)]`
/// keeps older payloads deserializable.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VariantRefinement {
    /// Block whose entry environment gains the refinement.
    pub block: usize,
    /// Scrutinee variable the pattern matched.
    pub variable: String,
    /// Variant the pattern pins the scrutinee to.
    pub variant: VariantValue,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A function lowered to a control-flow graph.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct FunctionGraph {
    /// Function name (for reporting).
    pub name: String,
    /// Index of the entry block in `blocks`.
    pub entry: usize,
    /// Blocks indexed by block id.
    pub blocks: Vec<BasicBlock>,
    /// Ordered parameter names, when the frontend records them
    /// (interprocedural summaries, roadmap 2D/D4). Empty for
    /// parameterless functions and deferred contexts (closures,
    /// async blocks) that have no call-graph entity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<String>,
    /// Entity qualifier matching call-graph entity ids (`name` for
    /// free functions, `Type::method`/`Class::method` for members),
    /// when the frontend can determine it. `None` for deferred
    /// contexts and ambiguous cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualifier: Option<String>,
    /// `true` when `params[0]` is an implicit receiver binding that
    /// receiver calls (`recv.m(...)`) map onto — Go method receivers
    /// and self-style first parameters. When `false`, only the
    /// literal parameter name `self` triggers receiver mapping.
    #[serde(default, skip_serializing_if = "is_false")]
    pub receiver_param: bool,
    /// Canonical entity id (`function:{file}::{entity}`) for graphs
    /// that name a real callable — the D2 stable-identity slice
    /// (`docs/decisions/analysis-orchestration.md` §2). `None` for
    /// deferred contexts (closures, lambdas, async blocks) and
    /// frontends that cannot name an entity; stamped by
    /// [`FunctionGraph::assign_function_id`] at lowering time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function_id: Option<String>,
    /// `true` for deferred contexts — closures, lambdas, async
    /// blocks, function literals — which have no call-graph entity.
    /// Set structurally by each lowering at graph construction
    /// (AUDIT-DF-005); [`FunctionGraph::assign_function_id`] leaves
    /// `function_id` unset for these graphs regardless of `name`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub deferred: bool,
    /// Conditional edges with their guard expressions. Empty for
    /// graphs whose frontend does not annotate branches yet;
    /// `#[serde(default)]` keeps pre-guard payloads deserializable.
    #[serde(default)]
    pub branches: Vec<BranchGuard>,
    /// Edges taken on the error/exception path (X9 first slice).
    /// Empty for frontends that do not model error flow yet;
    /// `#[serde(default)]` keeps pre-error-edge payloads
    /// deserializable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_edges: Vec<ErrorEdge>,
    /// Canonical loop-induction bounds recognized at lowering time
    /// (X10 first slice). Empty for loops the frontend cannot
    /// summarize; `#[serde(default)]` keeps older payloads
    /// deserializable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inductions: Vec<LoopInduction>,
    /// Variant-state refinements pinned by `match`/`if let`/`while
    /// let` patterns at dedicated arm/body block entries (X12
    /// narrowing slice). Empty for graphs whose frontend does not
    /// annotate patterns yet; `#[serde(default)]` keeps older
    /// payloads deserializable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variant_refinements: Vec<VariantRefinement>,
    /// Blocks where an uncaught propagating exit terminates (X9
    /// follow-on — `docs/decisions/uncaught-propagation-exits.md`):
    /// uncaught `raise`/`throw` sites and dedicated propagation
    /// exits (the Rust `?`/panic exit block). Normal returns,
    /// `break`/`continue`, and function-end fallthrough are *not*
    /// propagation exits; `#[serde(default)]` keeps older payloads
    /// deserializable.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub propagation_exits: BTreeSet<usize>,
}

impl FunctionGraph {
    /// Stamp the canonical entity id (`function:{file}::{entity}`)
    /// onto this graph — the D2 stable-identity slice. Deferred
    /// contexts ([`FunctionGraph::deferred`]: closures, lambdas,
    /// async blocks, function literals) and empty names keep `None`:
    /// they have no call-graph entity. The entity qualifier is the
    /// recorded `qualifier` (`Type::method`) when present, else the
    /// bare `name`.
    pub fn assign_function_id(&mut self, file: &Path) {
        if self.deferred || self.name.is_empty() {
            return;
        }
        let entity = self.qualifier.clone().unwrap_or_else(|| self.name.clone());
        self.function_id = Some(crate::entity::function_entity_id(file, &entity));
    }
}

/// One reaching-definitions result: which definitions of `variable`
/// may reach the use at `use_pos`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ReachingDefinition {
    /// Function the result belongs to.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// Definitions that may reach this use. Empty means no definition
    /// reaches it (e.g., a use before any definition on some path).
    pub reaching: Vec<Definition>,
}

/// Per-block transfer summary for reaching definitions.
struct BlockTransfer {
    /// Definitions of each variable that reach the end of the block
    /// (the last definition of each variable in the block).
    gen: HashMap<DefId, Definition>,
    /// Variables defined anywhere in the block.
    defined_vars: HashSet<String>,
}

fn block_transfer(block: &BasicBlock) -> BlockTransfer {
    // Last definition per variable wins within a block.
    let mut last_def: HashMap<&str, &Definition> = HashMap::new();
    let mut defined_vars = HashSet::new();
    for stmt in &block.statements {
        for def in &stmt.defs {
            defined_vars.insert(def.variable.clone());
            // Uninitialized declarations (`int x;`) bind the name but
            // assign nothing: they kill incoming definitions of the
            // variable (a fresh binding) yet contribute no reaching
            // definition of their own.
            if !def.uninitialized {
                last_def.insert(def.variable.as_str(), def);
            }
        }
    }
    BlockTransfer {
        gen: last_def.into_values().map(|d| (d.id, d.clone())).collect(),
        defined_vars,
    }
}

/// Run reaching-definitions analysis over a function CFG.
///
/// Standard forward may-analysis: `in[b]` is the union of `out` sets of
/// predecessors; `out[b]` keeps incoming definitions of variables the
/// block does not redefine, plus the block's own last definitions.
/// Iterates to a fixpoint, then walks each block recording, for every
/// use, the definitions of that variable live at that point.
pub fn reaching_definitions(func: &FunctionGraph) -> Vec<ReachingDefinition> {
    let transfers: Vec<BlockTransfer> = func.blocks.iter().map(block_transfer).collect();

    // def_id -> Definition lookup for result reconstruction.
    let mut defs_by_id: HashMap<DefId, &Definition> = HashMap::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for def in &stmt.defs {
                defs_by_id.insert(def.id, def);
            }
        }
    }

    // predecessors
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    // in[b] / out[b]: sets of DefId
    let mut ins: Vec<HashSet<DefId>> = vec![HashSet::new(); func.blocks.len()];
    let mut outs: Vec<HashSet<DefId>> = vec![HashSet::new(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let mut new_in: HashSet<DefId> = HashSet::new();
            for &p in &preds[block.id] {
                new_in.extend(outs[p].iter().copied());
            }
            let transfer = &transfers[block.id];
            let mut new_out: HashSet<DefId> = transfer.gen.keys().copied().collect();
            for &d in &new_in {
                let def = defs_by_id[&d];
                if !transfer.defined_vars.contains(&def.variable) {
                    new_out.insert(d);
                }
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    // Result pass: walk statements in order, tracking live definitions.
    let mut results = Vec::new();
    for block in &func.blocks {
        // Live set at block entry: in[b], but resolved to Definitions.
        let mut live: HashMap<String, Vec<DefId>> = HashMap::new(); // var -> def ids
        for &d in &ins[block.id] {
            let def = defs_by_id[&d];
            live.entry(def.variable.clone()).or_default().push(d);
        }

        for stmt in &block.statements {
            for u in &stmt.uses {
                let mut reaching: Vec<Definition> = live
                    .get(&u.variable)
                    .map(|ids| {
                        ids.iter()
                            .filter_map(|id| defs_by_id.get(id).map(|d| (*d).clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                // `ins` sets are HashSets, so reaching order would
                // otherwise follow hash iteration — sort by source
                // position for deterministic results and fact payloads.
                reaching.sort_by(|a, b| {
                    (a.pos.row, a.pos.col, &a.variable).cmp(&(b.pos.row, b.pos.col, &b.variable))
                });
                results.push(ReachingDefinition {
                    function: func.name.clone(),
                    variable: u.variable.clone(),
                    use_pos: u.pos,
                    reaching,
                });
            }
            // Apply defs: kill all live defs of the variable, add new.
            // Uninitialized declarations clear the variable's live set
            // without contributing a definition.
            for def in &stmt.defs {
                if def.uninitialized {
                    live.insert(def.variable.clone(), Vec::new());
                } else {
                    live.insert(def.variable.clone(), vec![def.id]);
                }
            }
        }
    }

    results
}

/// Liveness results for one basic block: variables live at entry and
/// at exit (may-liveness, backward analysis), plus per-statement live
/// sets within the block.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BlockLiveness {
    /// Index into `FunctionGraph::blocks`.
    pub block: usize,
    /// Variables that may be used before being redefined on some path
    /// from block entry.
    pub live_in: BTreeSet<String>,
    /// Variables that may be used after the block on some path.
    pub live_out: BTreeSet<String>,
    /// Per-statement live sets in statement order: `stmts[0].live_in`
    /// equals `live_in` and the last `live_out` equals `live_out`.
    /// Empty for blocks without statements. `#[serde(default)]` keeps
    /// pre-statement-granularity payloads deserializable.
    #[serde(default)]
    pub stmts: Vec<StmtLiveness>,
}

/// Variables live immediately before and after one statement.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StmtLiveness {
    /// Index into `BasicBlock::statements`.
    pub stmt: usize,
    /// Variables that may be used by this statement or later before
    /// being redefined.
    pub live_in: BTreeSet<String>,
    /// Variables that may be used after this statement on some path.
    pub live_out: BTreeSet<String>,
}

/// Per-block transfer summary for liveness.
struct LivenessTransfer {
    /// Variables used in the block before any definition of them
    /// within the block (upward-exposed uses).
    gen: BTreeSet<String>,
    /// Variables defined anywhere in the block (killed at entry).
    kill: BTreeSet<String>,
}

fn liveness_transfer(block: &BasicBlock) -> LivenessTransfer {
    let mut defined = BTreeSet::new();
    let mut gen = BTreeSet::new();
    for stmt in &block.statements {
        // Uses are observed before this statement's defs, matching the
        // CFG contract (`x = x + 1` uses the old x).
        for u in &stmt.uses {
            if !defined.contains(&u.variable) {
                gen.insert(u.variable.clone());
            }
        }
        for d in &stmt.defs {
            defined.insert(d.variable.clone());
        }
    }
    LivenessTransfer { gen, kill: defined }
}

/// Run liveness analysis over a function CFG.
///
/// Standard backward may-analysis: `out[b]` is the union of `in` sets of
/// successors; `in[b] = gen[b] ∪ (out[b] − kill[b])`. Iterates to a
/// fixpoint. A variable live at a point may be read later on some path;
/// liveness does not imply the variable holds a meaningful value.
///
/// Each [`BlockLiveness`] also carries per-statement live sets
/// ([`BlockLiveness::stmts`]): after the block fixpoint, statements are
/// walked backward from `live_out` applying the defs-kill/uses-gen
/// transfer, giving statement-granularity liveness within the block.
pub fn liveness(func: &FunctionGraph) -> Vec<BlockLiveness> {
    let transfers: Vec<LivenessTransfer> = func.blocks.iter().map(liveness_transfer).collect();

    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &s in &block.successors {
            if s < succs.len() {
                succs[block.id].push(s);
            }
        }
    }

    let mut ins: Vec<BTreeSet<String>> = vec![BTreeSet::new(); func.blocks.len()];
    let mut outs: Vec<BTreeSet<String>> = vec![BTreeSet::new(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let mut new_out: BTreeSet<String> = BTreeSet::new();
            for &s in &succs[block.id] {
                new_out.extend(ins[s].iter().cloned());
            }
            let transfer = &transfers[block.id];
            let mut new_in = transfer.gen.clone();
            for v in new_out.difference(&transfer.kill) {
                new_in.insert(v.clone());
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    func.blocks
        .iter()
        .map(|b| {
            // Per-statement sets: walk backward from the block's
            // live-out, applying each statement's defs-then-uses
            // transfer (defs kill, uses gen — the mirror of the
            // forward `liveness_transfer` walk).
            let mut stmts = Vec::with_capacity(b.statements.len());
            let mut live = outs[b.id].clone();
            for (i, stmt) in b.statements.iter().enumerate().rev() {
                let live_out = live.clone();
                for d in &stmt.defs {
                    live.remove(&d.variable);
                }
                for u in &stmt.uses {
                    live.insert(u.variable.clone());
                }
                stmts.push(StmtLiveness {
                    stmt: i,
                    live_in: live.clone(),
                    live_out,
                });
            }
            stmts.reverse();
            BlockLiveness {
                block: b.id,
                live_in: ins[b.id].clone(),
                live_out: outs[b.id].clone(),
                stmts,
            }
        })
        .collect()
}

/// One use-def chain: a definition and the uses it may reach.
///
/// This is the def→uses direction complementary to
/// [`ReachingDefinition`] (use→defs). Derived from
/// [`reaching_definitions`]; definitions that reach no use are
/// omitted (dead-store analysis covers them).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UseDefChain {
    /// Function the chain belongs to.
    pub function: String,
    /// The definition site.
    pub definition: Definition,
    /// Uses this definition may reach, sorted by position.
    pub uses: Vec<VariableUse>,
}

/// Run use-def chain extraction over a function CFG.
///
/// Inverts [`reaching_definitions`]: for every definition, collects
/// the uses it may reach. Chains are sorted by definition position;
/// uses within a chain are sorted by position. Every definition gets
/// a chain — a definition reaching no use yields an empty `uses`
/// list, which is exactly the premise evidence `dead_store` and
/// `unused_variable` finding facts link to via `derived_from`
/// (AUDIT-CLI-004).
pub fn use_def_chains(func: &FunctionGraph) -> Vec<UseDefChain> {
    // Index every definition in the function by DefId.
    let mut defs: HashMap<DefId, Definition> = HashMap::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for def in &stmt.defs {
                defs.insert(def.id, def.clone());
            }
        }
    }

    let mut uses_by_def: HashMap<DefId, Vec<VariableUse>> = HashMap::new();
    for r in reaching_definitions(func) {
        for d in &r.reaching {
            uses_by_def.entry(d.id).or_default().push(VariableUse {
                variable: r.variable.clone(),
                pos: r.use_pos,
            });
        }
    }

    let mut chains: Vec<UseDefChain> = defs
        .into_iter()
        .map(|(id, definition)| {
            let mut uses = uses_by_def.remove(&id).unwrap_or_default();
            uses.sort_by_key(|u| (u.pos.row, u.pos.col));
            uses.dedup();
            UseDefChain {
                function: func.name.clone(),
                definition,
                uses,
            }
        })
        .collect();
    chains.sort_by_key(|c| (c.definition.pos.row, c.definition.pos.col));
    chains
}

/// Whether a binding name is intentionally unused by convention
/// (`_`, `_name`, and Rust's `self` receiver parameter).
fn is_intentional_unused(name: &str) -> bool {
    name == "self" || name.starts_with('_')
}

/// A dead store: a definition whose value is never used.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DeadStore {
    /// Function the store belongs to.
    pub function: String,
    /// Variable being defined.
    pub variable: String,
    /// Position of the definition.
    pub pos: SourcePos,
}

/// Run dead-store detection over a function CFG.
///
/// A definition is dead when its variable is not live immediately after
/// the defining statement: no path from that point reads the value
/// before it is overwritten or the function exits. Built on may-liveness
/// (`liveness`), so a reported store is dead on *every* path — the
/// analysis is conservative in the safe direction and does not flag
/// stores whose values may be used. Variable identity is by name, so a
/// store is only dead if no same-named variable is used later either.
/// Intentionally-unused names (`_`, `_name`, `self`) are not reported.
pub fn dead_stores(func: &FunctionGraph) -> Vec<DeadStore> {
    // Blocks unreachable from the entry are dead code — `unreachable_blocks`
    // owns that finding; their stores are not separately reported.
    let reachable = reachable_blocks(func);
    // live_out per block from the block-level liveness fixpoint.
    let live_out: HashMap<usize, BTreeSet<String>> = liveness(func)
        .into_iter()
        .map(|b| (b.block, b.live_out))
        .collect();

    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable.get(block.id).copied().unwrap_or(false) {
            continue;
        }
        // Variables live at the current point, walking backward.
        let mut live = live_out.get(&block.id).cloned().unwrap_or_default();
        for stmt in block.statements.iter().rev() {
            for def in &stmt.defs {
                // Uninitialized declarations (`int x;`) bind the name
                // but store nothing — they are not dead stores; a
                // later real assignment owns the store finding.
                if def.uninitialized {
                    continue;
                }
                if !live.contains(&def.variable) && !is_intentional_unused(&def.variable) {
                    results.push(DeadStore {
                        function: func.name.clone(),
                        variable: def.variable.clone(),
                        pos: def.pos,
                    });
                }
            }
            // Backward transfer for the statement: uses are observed
            // before defs, so live_before = uses ∪ (live_after − defs).
            for def in &stmt.defs {
                live.remove(&def.variable);
            }
            for u in &stmt.uses {
                live.insert(u.variable.clone());
            }
        }
    }

    results.sort_by_key(|d| (d.pos.row, d.pos.col));
    results
}

/// An unused variable binding: a definition whose variable is never
/// read anywhere in the function. Function parameters count — they are
/// entry-block definitions like any other binding.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UnusedVariable {
    /// Function the binding belongs to.
    pub function: String,
    /// Variable name being bound.
    pub variable: String,
    /// Position of the definition.
    pub pos: SourcePos,
}

/// Run unused-variable detection over a function CFG.
///
/// A binding is unused when its variable name has no [`VariableUse`]
/// anywhere in the function — a whole-function check, not a
/// per-program-point one, so it complements rather than duplicates
/// dead-store detection: a dead store's value may still be read on some
/// path, while an unused binding's variable is never read at all.
/// Variable identity is by name (same caveat as the other analyses): a
/// shadowed or same-named variable anywhere in the function counts as
/// a use. Intentionally-unused names (`_`, `_name`, `self`) are not
/// reported.
pub fn unused_variables(func: &FunctionGraph) -> Vec<UnusedVariable> {
    // Only reachable blocks count: bindings and uses in dead code are
    // reported by `unreachable_blocks`, not as unused variables.
    let reachable = reachable_blocks(func);
    let used: HashSet<&str> = func
        .blocks
        .iter()
        .filter(|b| reachable.get(b.id).copied().unwrap_or(false))
        .flat_map(|b| &b.statements)
        .flat_map(|s| &s.uses)
        .map(|u| u.variable.as_str())
        .collect();

    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable.get(block.id).copied().unwrap_or(false) {
            continue;
        }
        for stmt in &block.statements {
            for def in &stmt.defs {
                if !used.contains(def.variable.as_str()) && !is_intentional_unused(&def.variable) {
                    results.push(UnusedVariable {
                        function: func.name.clone(),
                        variable: def.variable.clone(),
                        pos: def.pos,
                    });
                }
            }
        }
    }

    results.sort_by_key(|u| (u.pos.row, u.pos.col));
    results
}

/// An unreachable basic block: no path from the function entry reaches
/// it, so every statement in it is dead code.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UnreachableBlock {
    /// Function the block belongs to.
    pub function: String,
    /// Index into `FunctionGraph::blocks`.
    pub block: usize,
    /// Sorted, deduplicated variable names used or defined by the
    /// dead block's statements — identifies *what* is dead, not just
    /// where (e.g. `cs_after` in `return 1; int cs_after = 2;`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<String>,
}

/// Run unreachable-block detection over a function CFG.
///
/// Forward reachability from the entry block over successor edges;
/// any block not visited is unreachable. Block granularity: all
/// statements in an unreachable block are dead. Frontends lower
/// dead fallthrough (statements after `return`/`break`/`continue`/
/// `goto`) into predecessor-less orphan blocks, so post-terminator
/// dead code is reported here too; a `goto`/label that revives a dead
/// region adds a real edge and correctly restores reachability.
/// Blocks with no statements (pure structural joins, e.g. unused
/// loop-exit blocks) are not reported; any statement — including an
/// inert `return`/`break`/`continue` — still counts as dead code.
pub fn unreachable_blocks(func: &FunctionGraph) -> Vec<UnreachableBlock> {
    let mut reachable = vec![false; func.blocks.len()];
    let mut stack = vec![func.entry];
    while let Some(id) = stack.pop() {
        if id >= func.blocks.len() || reachable[id] {
            continue;
        }
        reachable[id] = true;
        for &succ in &func.blocks[id].successors {
            stack.push(succ);
        }
    }

    func.blocks
        .iter()
        .filter(|b| !reachable[b.id] && !b.statements.is_empty())
        .map(|b| {
            let mut variables: Vec<String> = b
                .statements
                .iter()
                .flat_map(|s| {
                    s.uses
                        .iter()
                        .map(|u| u.variable.clone())
                        .chain(s.defs.iter().map(|d| d.variable.clone()))
                })
                .collect();
            variables.sort();
            variables.dedup();
            UnreachableBlock {
                function: func.name.clone(),
                block: b.id,
                variables,
            }
        })
        .collect()
}

/// An uninitialized-use analysis result (roadmap 2.2 additional
/// analyses; capability catalog X1): a use of a function-local
/// variable that is not definitely assigned at that program point.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UninitializedUse {
    /// Function containing the use.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use (zero-based row/col).
    pub use_pos: SourcePos,
    /// `true` when no definition of the variable may reach the use —
    /// the variable is uninitialized on every path (a definite
    /// finding). `false` when some definition may reach but the
    /// variable is not assigned on every path — a possible
    /// uninitialized use (e.g. assigned only inside one `if` arm).
    pub definite: bool,
}

/// Run uninitialized-use analysis over a function CFG — the
/// definite-assignment slice of roadmap 2.2 / capability catalog X1.
///
/// A use is reported only when its variable is *local*: bound by at
/// least one definition somewhere in this graph. Uses of globals,
/// imports, type names, `this`/`super` roots, and names captured
/// from enclosing scopes (which have no definition in a deferred
/// context's graph) are never reported. Two result classes:
///
/// - `definite` — no definition of the variable may reach the use
///   (reaching definitions is empty), so the variable is
///   uninitialized on every path. This is the strong direction of a
///   may-analysis and should be rare.
/// - possible (`definite == false`) — some definition may reach but
///   the variable is not in the must-analysis assigned set at the
///   use point, so at least one path reaches the use unassigned.
///
/// Variable identity is by name, matching the rest of this module;
/// unreachable blocks are excluded. Parameter bindings count as
/// definitions (frontends emit them at entry), so parameters are
/// never reported. Language-level approximations apply: JS `var`
/// hoisting is not modeled (a use textually before the declaration
/// reports even though the binding exists), Python `global`
/// declarations are not distinguished from locals, and shadowed
/// same-named bindings merge.
pub fn uninitialized_uses(func: &FunctionGraph) -> Vec<UninitializedUse> {
    // Local variables: names bound by at least one definition in
    // this graph.
    let mut locals = BTreeSet::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for def in &stmt.defs {
                locals.insert(def.variable.clone());
            }
        }
    }
    if locals.is_empty() {
        return Vec::new();
    }

    let reachable = reachable_blocks(func);

    // May-reach per use: `reaching_definitions` reports, for every
    // use, the definitions of that variable that may reach it. An
    // empty set means the variable is uninitialized on every path —
    // the definite class.
    let mut no_reaching: HashSet<(String, usize, usize)> = HashSet::new();
    for r in reaching_definitions(func) {
        if r.reaching.is_empty() {
            no_reaching.insert((r.variable, r.use_pos.row, r.use_pos.col));
        }
    }

    // Must-analysis: `available_variables` gives, per block, the
    // variables defined on every path to block entry; walking
    // statements refines that to each use point (uses are observed
    // before the statement's own definitions, matching the CFG
    // contract).
    let mut avail_in: Vec<BTreeSet<String>> = vec![BTreeSet::new(); func.blocks.len()];
    for a in available_variables(func) {
        avail_in[a.block] = a.available_in;
    }

    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut assigned = avail_in[block.id].clone();
        for stmt in &block.statements {
            for u in &stmt.uses {
                if !locals.contains(&u.variable) {
                    continue;
                }
                let key = (u.variable.clone(), u.pos.row, u.pos.col);
                let definite = no_reaching.contains(&key);
                if definite || !assigned.contains(&u.variable) {
                    results.push(UninitializedUse {
                        function: func.name.clone(),
                        variable: u.variable.clone(),
                        use_pos: u.pos,
                        definite,
                    });
                }
            }
            for def in &stmt.defs {
                // Uninitialized declarations (`int x;`) reset the
                // binding to unassigned rather than marking it
                // defined.
                if def.uninitialized {
                    assigned.remove(&def.variable);
                } else {
                    assigned.insert(def.variable.clone());
                }
            }
        }
    }

    results.sort_by(|a, b| {
        (a.use_pos.row, a.use_pos.col, &a.variable).cmp(&(
            b.use_pos.row,
            b.use_pos.col,
            &b.variable,
        ))
    });
    results
}

/// Available-variables results for one basic block: variables defined
/// on *every* path to block entry/exit (a must-analysis, the
/// variable-granularity form of classic available-expressions).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BlockAvailable {
    /// Index into `FunctionGraph::blocks`.
    pub block: usize,
    /// Variables defined on every path reaching block entry.
    pub available_in: BTreeSet<String>,
    /// Variables defined on every path reaching block exit.
    pub available_out: BTreeSet<String>,
}

/// Run available-variables analysis over a function CFG.
///
/// Standard forward must-analysis: `in[b]` is the *intersection* of
/// `out` sets of predecessors (a variable is available only when every
/// path defines it); `out[b] = in[b] ∪ defined(b)`. Block statements are
/// straight-line, so any definition in a block is on every path through
/// it — redefinition does not remove availability (the variable remains
/// definitely assigned). `in[entry]` is empty; unreachable blocks (no
/// predecessors) get the universe of all mentioned variables as their
/// `in` set, the standard must-analysis boundary. Variable identity is
/// by name, matching the rest of this module.
pub fn available_variables(func: &FunctionGraph) -> Vec<BlockAvailable> {
    // Universe: every variable mentioned anywhere (the must-boundary).
    let mut universe = BTreeSet::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for u in &stmt.uses {
                universe.insert(u.variable.clone());
            }
            for d in &stmt.defs {
                universe.insert(d.variable.clone());
            }
        }
    }

    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    let defined: Vec<BTreeSet<String>> = func
        .blocks
        .iter()
        .map(|b| {
            b.statements
                .iter()
                .flat_map(|s| {
                    s.defs
                        .iter()
                        .filter(|d| !d.uninitialized)
                        .map(|d| d.variable.clone())
                })
                .collect()
        })
        .collect();

    // Must-analyses iterate from the top (universe): intersection can
    // only shrink sets, so starting empty would under-approximate.
    let mut ins: Vec<BTreeSet<String>> = vec![universe.clone(); func.blocks.len()];
    let mut outs: Vec<BTreeSet<String>> = vec![universe.clone(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            // in[b] = intersection of predecessor outs; entry and
            // unreachable blocks get the boundary value.
            let new_in = if block.id == func.entry || preds[block.id].is_empty() {
                if block.id == func.entry {
                    BTreeSet::new()
                } else {
                    universe.clone()
                }
            } else {
                let mut it = preds[block.id].iter();
                let mut inter = outs[*it.next().unwrap()].clone();
                for &p in it {
                    inter = inter.intersection(&outs[p]).cloned().collect();
                }
                inter
            };
            let mut new_out = new_in.clone();
            new_out.extend(defined[block.id].iter().cloned());
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    func.blocks
        .iter()
        .map(|b| BlockAvailable {
            block: b.id,
            available_in: ins[b.id].clone(),
            available_out: outs[b.id].clone(),
        })
        .collect()
}

/// Available-definitions results for one basic block: the definition
/// sites that reach block entry/exit on *every* path (a must-analysis,
/// the definition-site counterpart of [`available_variables`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BlockAvailableDefs {
    /// Index into `FunctionGraph::blocks`.
    pub block: usize,
    /// Definitions reaching block entry on every path, sorted by
    /// position.
    pub available_in: Vec<DefSite>,
    /// Definitions reaching block exit on every path, sorted by
    /// position.
    pub available_out: Vec<DefSite>,
}

/// Run available-definitions analysis over a function CFG.
///
/// Standard forward must-analysis over definition sites: `in[b]` is the
/// *intersection* of `out` sets of predecessors (a definition is
/// available only when every path carries it); `out[b]` keeps incoming
/// definitions of variables the block does not redefine, plus the
/// block's own last definition per variable. This is the must-counterpart
/// of [`reaching_definitions`]: where reaching definitions answers "which
/// definitions *may* reach a use", available definitions answers "which
/// definitions reach a point with certainty". `in[entry]` is empty;
/// unreachable blocks (no predecessors) get the universe of all
/// definition sites, the standard must-analysis boundary.
pub fn available_definitions(func: &FunctionGraph) -> Vec<BlockAvailableDefs> {
    let transfers: Vec<BlockTransfer> = func.blocks.iter().map(block_transfer).collect();

    // def_id -> Definition lookup for result reconstruction.
    let mut defs_by_id: HashMap<DefId, &Definition> = HashMap::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for def in &stmt.defs {
                defs_by_id.insert(def.id, def);
            }
        }
    }
    let universe: HashSet<DefId> = defs_by_id.keys().copied().collect();

    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    // Must-analyses iterate from the top (universe): intersection can
    // only shrink sets, so starting empty would under-approximate.
    let mut ins: Vec<HashSet<DefId>> = vec![universe.clone(); func.blocks.len()];
    let mut outs: Vec<HashSet<DefId>> = vec![universe.clone(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let new_in = if block.id == func.entry {
                HashSet::new()
            } else if preds[block.id].is_empty() {
                universe.clone()
            } else {
                let mut it = preds[block.id].iter();
                let mut inter = outs[*it.next().unwrap()].clone();
                for &p in it {
                    inter = inter.intersection(&outs[p]).copied().collect();
                }
                inter
            };
            let transfer = &transfers[block.id];
            let mut new_out: HashSet<DefId> = transfer.gen.keys().copied().collect();
            for &d in &new_in {
                let def = defs_by_id[&d];
                if !transfer.defined_vars.contains(&def.variable) {
                    new_out.insert(d);
                }
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    let to_sites = |ids: &HashSet<DefId>| -> Vec<DefSite> {
        let mut sites: Vec<DefSite> = ids
            .iter()
            .map(|id| {
                let def = defs_by_id[id];
                DefSite {
                    variable: def.variable.clone(),
                    row: def.pos.row,
                    col: def.pos.col,
                }
            })
            .collect();
        sites.sort_by_key(|s| (s.row, s.col));
        sites
    };

    func.blocks
        .iter()
        .map(|b| BlockAvailableDefs {
            block: b.id,
            available_in: to_sites(&ins[b.id]),
            available_out: to_sites(&outs[b.id]),
        })
        .collect()
}

/// A definition that recomputes an expression already available at
/// that point — a common-subexpression candidate.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ExprRecompute {
    /// The expression recomputed by the definition.
    pub expr: Expr,
    /// Row of the recomputing definition (zero-based).
    pub row: usize,
    /// Column of the recomputing definition (zero-based).
    pub col: usize,
}

/// An expression use observed during available-expressions transfer:
/// whether the expression was already available at that program
/// point. `available = true` marks a common-subexpression reuse
/// opportunity; `false` means the expression had to be (re)computed
/// at the use site on some path.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ExprUseResult {
    /// The expression read.
    pub expr: Expr,
    /// Row of the use (zero-based).
    pub row: usize,
    /// Column of the use (zero-based).
    pub col: usize,
    /// Whether the expression was available on every path at the use
    /// point.
    pub available: bool,
}

/// Available-expressions results for one basic block: compound
/// expressions computed on *every* path to block entry/exit (a
/// must-analysis, the expression-granularity counterpart of
/// [`available_variables`]).
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockAvailableExprs {
    /// Index into `FunctionGraph::blocks`.
    pub block: usize,
    /// Expressions available at block entry, sorted.
    pub available_in: Vec<Expr>,
    /// Expressions available at block exit, sorted.
    pub available_out: Vec<Expr>,
    /// Definitions in this block that recompute an expression already
    /// available at that point, in statement order.
    pub recomputed: Vec<ExprRecompute>,
    /// Recorded expression uses in this block with their
    /// availability at each program point, in statement order.
    #[serde(default)]
    pub expr_uses: Vec<ExprUseResult>,
}

/// The compound expression a definition computes, when the frontend
/// recorded one. Only `Unary`/`Binary` [`Expr`] trees count —
/// constants and bare variable references are trivial and excluded.
fn compound_expr(value: &Option<DefValue>) -> Option<Expr> {
    match value {
        Some(DefValue::Expr(e @ (Expr::Unary { .. } | Expr::Binary { .. }))) => Some(e.clone()),
        _ => None,
    }
}

/// All variable names an expression reads.
fn expr_vars<'a>(expr: &'a Expr, out: &mut BTreeSet<&'a str>) {
    match expr {
        Expr::Const(_) | Expr::Variant(_) => {}
        Expr::Var(v) => {
            out.insert(v.as_str());
        }
        Expr::Unary { expr, .. } => expr_vars(expr, out),
        Expr::Binary { lhs, rhs, .. } => {
            expr_vars(lhs, out);
            expr_vars(rhs, out);
        }
    }
}

/// Whether an expression reads `var` anywhere.
fn expr_reads_var(expr: &Expr, var: &str) -> bool {
    let mut vars = BTreeSet::new();
    expr_vars(expr, &mut vars);
    vars.contains(var)
}

/// Statement-ordered transfer for one block: each recorded
/// [`ExprUse`] is checked against the available set *before* the
/// statement's definitions apply (uses never modify availability —
/// reading an expression does not make it available downstream).
/// Each definition then kills tracked expressions that read the
/// defined variable and contributes its own compound right-hand-side
/// expression — unless the expression reads the variable being
/// defined, in which case the fresh operands make it unavailable
/// (e.g. `x = x + 1` does not make `x + 1` available). Definitions
/// whose right-hand side is already available are recorded as
/// recomputations.
fn block_expr_transfer(
    block: &BasicBlock,
    in_set: &BTreeSet<Expr>,
) -> (BTreeSet<Expr>, Vec<ExprRecompute>, Vec<ExprUseResult>) {
    let mut avail = in_set.clone();
    let mut recomputed = Vec::new();
    let mut uses = Vec::new();
    for stmt in &block.statements {
        for u in &stmt.expr_uses {
            uses.push(ExprUseResult {
                expr: u.expr.clone(),
                row: u.pos.row,
                col: u.pos.col,
                available: avail.contains(&u.expr),
            });
        }
        for def in &stmt.defs {
            avail.retain(|e| !expr_reads_var(e, &def.variable));
            if let Some(e) = compound_expr(&def.value) {
                if avail.contains(&e) {
                    recomputed.push(ExprRecompute {
                        expr: e.clone(),
                        row: def.pos.row,
                        col: def.pos.col,
                    });
                }
                if !expr_reads_var(&e, &def.variable) {
                    avail.insert(e);
                }
            }
        }
    }
    (avail, recomputed, uses)
}

/// Run available-expressions analysis over a function CFG.
///
/// Standard forward must-analysis over the compound [`Expr`] trees
/// recorded in [`Definition::value`]: `in[b]` is the *intersection* of
/// `out` sets of predecessors (an expression is available only when
/// every path computes it); `out[b]` is the block transfer of `in[b]`.
/// `in[entry]` is empty; unreachable blocks (no predecessors) get the
/// universe of all tracked expressions, the standard must-analysis
/// boundary. Only expressions the frontends could summarize
/// syntactically participate — calls, indexing, and other opaque
/// right-hand sides contribute kills (via their target variable) but
/// no generated expressions.
pub fn available_expressions(func: &FunctionGraph) -> Vec<BlockAvailableExprs> {
    // Universe: every compound expression computed anywhere.
    let mut universe = BTreeSet::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for def in &stmt.defs {
                if let Some(e) = compound_expr(&def.value) {
                    universe.insert(e);
                }
            }
        }
    }

    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    // Must-analyses iterate from the top (universe): intersection can
    // only shrink sets, so starting empty would under-approximate.
    let mut ins: Vec<BTreeSet<Expr>> = vec![universe.clone(); func.blocks.len()];
    let mut outs: Vec<BTreeSet<Expr>> = vec![universe.clone(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let new_in = if block.id == func.entry {
                BTreeSet::new()
            } else if preds[block.id].is_empty() {
                universe.clone()
            } else {
                let mut it = preds[block.id].iter();
                let mut inter = outs[*it.next().unwrap()].clone();
                for &p in it {
                    inter = inter.intersection(&outs[p]).cloned().collect();
                }
                inter
            };
            let (new_out, _, _) = block_expr_transfer(block, &new_in);
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    // Final pass with converged inputs to collect recomputations and
    // per-use-site availability.
    func.blocks
        .iter()
        .map(|b| {
            let (out, recomputed, expr_uses) = block_expr_transfer(b, &ins[b.id]);
            debug_assert_eq!(out, outs[b.id]);
            BlockAvailableExprs {
                block: b.id,
                available_in: ins[b.id].iter().cloned().collect(),
                available_out: outs[b.id].iter().cloned().collect(),
                recomputed,
                expr_uses,
            }
        })
        .collect()
}

/// A constant-propagation result: a variable use whose value is a
/// single known constant on every path reaching it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ConstantFact {
    /// Function the result belongs to.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// The constant value the variable holds at the use.
    pub value: ConstValue,
}

/// Per-variable lattice for constant propagation. `Const` is a known
/// constant; `Overdefined` means the variable is not a single constant
/// on every path (it varies, is undefined, or was assigned a
/// non-summarizable expression). Variables absent from an environment
/// are the top element (no information) and act as the meet identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConstLat {
    Const(ConstValue),
    Overdefined,
}

impl ConstLat {
    /// Lattice meet: equal constants keep the constant, everything
    /// else collapses to `Overdefined`.
    pub(crate) fn meet(&self, other: &ConstLat) -> ConstLat {
        match (self, other) {
            (ConstLat::Const(a), ConstLat::Const(b)) if a == b => ConstLat::Const(a.clone()),
            _ => ConstLat::Overdefined,
        }
    }
}

/// Evaluate a definition's summarized value against the incoming
/// environment. Definitions without a summarized value
/// ([`Definition::value`] `None`) are `Overdefined`: the variable was
/// assigned something that is not a known constant.
pub(crate) fn const_transfer(def: &Definition, env: &HashMap<String, ConstLat>) -> ConstLat {
    match &def.value {
        Some(DefValue::Const(c)) => ConstLat::Const(c.clone()),
        Some(DefValue::Var(u)) => match env.get(u) {
            Some(ConstLat::Const(c)) => ConstLat::Const(c.clone()),
            _ => ConstLat::Overdefined,
        },
        Some(DefValue::Expr(e)) => match e.eval(env) {
            Some(c) => ConstLat::Const(c),
            None => ConstLat::Overdefined,
        },
        // Variant constructors are never compile-time constants.
        Some(DefValue::Variant(_)) => ConstLat::Overdefined,
        // `env.get` returns `Option<&ConstLat>`; `Const` copies through,
        // `Overdefined` and absent (undefined on this path) do not.
        None => ConstLat::Overdefined,
    }
}

/// [`const_transfer`] plus an optional per-definition constant seed
/// resolved by `(block, statement, def)` position — the
/// interprocedural constant-propagation consumer seeds call results
/// this way (2D/D4 consumer slice). Seeds only exist for definitions
/// the frontend left unsummarized ([`Definition::value`] `None`), so
/// consulting the seed first cannot override a syntactically known
/// RHS.
fn const_transfer_seeded(
    def: &Definition,
    env: &HashMap<String, ConstLat>,
    seed: Option<&ConstLat>,
) -> ConstLat {
    if let Some(v) = seed {
        return v.clone();
    }
    const_transfer(def, env)
}

/// Run constant propagation over a function CFG.
///
/// Forward must-analysis over the per-variable lattice
/// {constant, overdefined} (variables absent from an environment are
/// the top/unknown element): `in[b]` is the meet of
/// predecessors' `out` environments; each statement's uses are
/// observed against the pre-statement environment (matching the
/// [`Statement`] contract) and each definition updates its variable
/// via [`const_transfer`]. Only uses whose variable is `Const` on
/// every reaching path are reported.
///
/// This is deliberately syntactic: it propagates literal constants
/// and bare-variable copies recorded by the frontend in
/// [`Definition::value`]. It does not evaluate arithmetic, Boolean
/// operators, or comparisons, does not fold branches, and treats any
/// non-summarizable assignment as `Overdefined`.
/// Per-block constant environments for a function CFG: the
/// fixpoint `in`/`out` environments plus the reachable-block mask.
/// Shared by [`constant_propagation`] and [`branch_pruning`].
struct ConstEnvs {
    ins: Vec<HashMap<String, ConstLat>>,
    outs: Vec<HashMap<String, ConstLat>>,
    reachable: Vec<bool>,
}

/// Blocks reachable from the entry block of `func`.
fn reachable_blocks(func: &FunctionGraph) -> Vec<bool> {
    let mut reachable = vec![false; func.blocks.len()];
    let mut worklist = vec![func.entry];
    reachable[func.entry] = true;
    while let Some(b) = worklist.pop() {
        for &s in &func.blocks[b].successors {
            if s < reachable.len() && !reachable[s] {
                reachable[s] = true;
                worklist.push(s);
            }
        }
    }
    reachable
}

/// Remove successor edges leaving blocks unreachable from the entry.
///
/// Frontends lower dead fallthrough into predecessor-less orphan
/// blocks, but constructs inside dead code can still wire edges out
/// of them (`break`/`continue`/`goto` to live targets, labeled
/// statements revived by a `goto`). Those edges are fictitious — dead
/// code never executes — and would let dead definitions pollute
/// forward may/must analyses (`reaching_definitions`,
/// `available_variables`, taint) through live successors. Call once
/// per graph after lowering, before analysis.
pub fn prune_unreachable_edges(func: &mut FunctionGraph) {
    let reachable = reachable_blocks(func);
    for (i, b) in func.blocks.iter_mut().enumerate() {
        if !reachable.get(i).copied().unwrap_or(false) {
            b.successors.clear();
        }
    }
    func.branches.retain(|g| {
        reachable.get(g.from).copied().unwrap_or(false)
            && reachable.get(g.to).copied().unwrap_or(false)
    });
}

/// Predecessor lists for every block of `func`.
fn predecessors(func: &FunctionGraph) -> Vec<Vec<usize>> {
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }
    preds
}

/// Compute per-block constant-propagation environments (the fixpoint
/// half of [`constant_propagation`]).
fn const_envs(func: &FunctionGraph) -> ConstEnvs {
    const_envs_seeded(func, None, None)
}

/// [`const_envs`] with an optional seed environment for the entry
/// block — interprocedural summaries seed parameter constants so
/// return expressions evaluate under known argument values (2D/D4).
/// The seed participates in the entry block's `in` environment like
/// any other predecessor contribution. `def_seeds` optionally
/// overrides individual definitions by `(block, statement, def)`
/// position — the interprocedural constant-propagation consumer uses
/// it to seed call results (2D/D4 consumer slice).
fn const_envs_seeded(
    func: &FunctionGraph,
    seed: Option<&HashMap<String, ConstLat>>,
    def_seeds: Option<&HashMap<(usize, usize, usize), ConstLat>>,
) -> ConstEnvs {
    let preds = predecessors(func);

    // Blocks unreachable from the entry never execute: exclude them
    // from the fixpoint and the result pass so their environments
    // cannot pollute reachable joins.
    let reachable = reachable_blocks(func);

    // in[b] / out[b]: variable -> lattice value
    let mut ins: Vec<HashMap<String, ConstLat>> = vec![HashMap::new(); func.blocks.len()];
    let mut outs: Vec<HashMap<String, ConstLat>> = vec![HashMap::new(); func.blocks.len()];

    // Worklist chaotic iteration: every reachable block is queued
    // once, then reprocessed only when a predecessor's `out`
    // environment changed. The previous full-sweep fixpoint needed
    // one sweep per CFG edge on chain-shaped graphs — quadratic on
    // long functions (e.g. redis `src/cluster.c`), which stalled
    // `strata corpus run --with-dataflow` for tens of minutes. The
    // equations are unchanged, so the fixpoint (and results) are
    // identical.
    let mut queued = vec![false; func.blocks.len()];
    let mut worklist: Vec<usize> = Vec::new();
    for (i, r) in reachable.iter().enumerate() {
        if *r {
            queued[i] = true;
            worklist.push(i);
        }
    }
    while let Some(b) = worklist.pop() {
        queued[b] = false;
        let block = &func.blocks[b];
        let mut new_in: HashMap<String, ConstLat> = if b == func.entry {
            seed.cloned().unwrap_or_default()
        } else {
            HashMap::new()
        };
        for &p in &preds[b] {
            for (var, val) in &outs[p] {
                new_in
                    .entry(var.clone())
                    .and_modify(|e| *e = e.meet(val))
                    .or_insert_with(|| val.clone());
            }
        }
        let mut new_out = new_in.clone();
        for (si, stmt) in block.statements.iter().enumerate() {
            for (di, def) in stmt.defs.iter().enumerate() {
                let dseed = def_seeds.and_then(|m| m.get(&(b, si, di)));
                new_out.insert(
                    def.variable.clone(),
                    const_transfer_seeded(def, &new_out, dseed),
                );
            }
        }
        ins[b] = new_in;
        if new_out != outs[b] {
            outs[b] = new_out;
            for &s in &block.successors {
                if s < queued.len() && reachable[s] && !queued[s] {
                    queued[s] = true;
                    worklist.push(s);
                }
            }
        }
    }

    ConstEnvs {
        ins,
        outs,
        reachable,
    }
}

pub fn constant_propagation(func: &FunctionGraph) -> Vec<ConstantFact> {
    const_facts(func, None)
}

/// Shared result pass for [`constant_propagation`] and
/// [`constant_propagation_interprocedural`]: replay each reachable
/// block, recording uses whose variable is a known constant, with
/// `def_seeds` applied at definition sites when present.
fn const_facts(
    func: &FunctionGraph,
    def_seeds: Option<&HashMap<(usize, usize, usize), ConstLat>>,
) -> Vec<ConstantFact> {
    let ConstEnvs { ins, reachable, .. } = const_envs_seeded(func, None, def_seeds);

    // Result pass: replay each reachable block, recording uses whose
    // variable is a known constant.
    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = ins[block.id].clone();
        for (si, stmt) in block.statements.iter().enumerate() {
            for u in &stmt.uses {
                if let Some(ConstLat::Const(c)) = env.get(&u.variable) {
                    results.push(ConstantFact {
                        function: func.name.clone(),
                        variable: u.variable.clone(),
                        use_pos: u.pos,
                        value: c.clone(),
                    });
                }
            }
            for (di, def) in stmt.defs.iter().enumerate() {
                let seed = def_seeds.and_then(|m| m.get(&(block.id, si, di)));
                env.insert(def.variable.clone(), const_transfer_seeded(def, &env, seed));
            }
        }
    }

    results
}

/// A statically-dead conditional edge: the frontend recorded a
/// [`BranchGuard`] on `from -> to` whose guard evaluates to `false`
/// under constant propagation at the end of `from` (roadmap 2.2
/// branch pruning).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DeadBranch {
    /// Function containing the edge.
    pub function: String,
    /// Source block of the pruned edge.
    pub from: usize,
    /// Destination block unreachable via this edge.
    pub to: usize,
    /// The guard expression that evaluated to a falsy constant.
    pub guard: Expr,
}

/// The falsy constants a guard may evaluate to: `Bool(false)` for
/// boolean conditions, and `Int(0)` for C-style truthiness tests
/// (and integer-zero conditions in other languages). Other constants
/// (`Int(n != 0)`, non-empty `Str`) are truthy; non-constant results
/// stay unknown.
fn guard_is_false(v: &ConstValue) -> bool {
    v.is_nullish() || matches!(v, ConstValue::Bool(false) | ConstValue::Int(0))
}

/// Run branch pruning over a function CFG.
///
/// Evaluates every [`BranchGuard`] against the constant-propagation
/// environment at the end of its source block. Guards that evaluate
/// to a falsy constant ([`guard_is_false`]) mark the edge as
/// statically dead; guards constant propagation cannot decide are
/// retried under interval analysis ([`interval_envs`]) — a guard
/// whose interval is exactly `{0}` is dead as well. Unknown or
/// truthy results are conservatively kept. Only frontend-annotated
/// guards participate — unannotated conditional edges are never
/// reported.
pub fn branch_pruning(func: &FunctionGraph) -> Vec<DeadBranch> {
    if func.branches.is_empty() {
        return Vec::new();
    }
    let ConstEnvs {
        outs, reachable, ..
    } = const_envs(func);
    let mut results = Vec::new();
    let mut undecided = Vec::new();
    for g in &func.branches {
        if g.from >= outs.len() || g.to >= func.blocks.len() || !reachable[g.from] {
            continue;
        }
        match g.guard.eval(&outs[g.from]) {
            Some(v) if guard_is_false(&v) => results.push(DeadBranch {
                function: func.name.clone(),
                from: g.from,
                to: g.to,
                guard: g.guard.clone(),
            }),
            Some(_) => {}
            None => undecided.push(g),
        }
    }
    if !undecided.is_empty() {
        let IntervalEnvs {
            outs: iouts,
            reachable: ireach,
            ..
        } = interval_envs(func);
        for g in undecided {
            if g.from >= iouts.len() || !ireach[g.from] {
                continue;
            }
            if interval_is_zero(&g.guard.eval_interval(&iouts[g.from])) {
                results.push(DeadBranch {
                    function: func.name.clone(),
                    from: g.from,
                    to: g.to,
                    guard: g.guard.clone(),
                });
            }
        }
    }
    results
}

// ---------------------------------------------------------------------
// Interval analysis — abstract interpretation over integer ranges
// ---------------------------------------------------------------------

/// Per-variable lattice element for interval analysis. `Interval` is
/// an inclusive integer range (`None` on `lo` means unbounded below,
/// on `hi` unbounded above); `Top` means "any value" — non-integer,
/// unknown, or too wide to bound. Variables absent from an
/// environment are `Top`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IntervalLat {
    /// Inclusive integer bounds.
    Interval { lo: Option<i64>, hi: Option<i64> },
    /// Any value.
    Top,
}

/// Evaluation-time interval: `i128` bounds with `i128::MIN`/`MAX` as
/// negative/positive infinity sentinels. Finite operand bounds always
/// originate from `i64` values, so `i128` arithmetic on them cannot
/// overflow; sentinel arithmetic uses saturating ops.
#[derive(Clone, Copy)]
struct IVal {
    lo: i128,
    hi: i128,
}

const NEG_INF: i128 = i128::MIN;
const POS_INF: i128 = i128::MAX;

fn iv_lo(b: Option<i64>) -> i128 {
    b.map_or(NEG_INF, |v| v as i128)
}

fn iv_hi(b: Option<i64>) -> i128 {
    b.map_or(POS_INF, |v| v as i128)
}

/// Convert a computed lower bound back: anything below `i64::MIN`
/// (including the `-∞` sentinel) is unbounded below.
fn iv_from_lo(v: i128) -> Option<i64> {
    if v < i64::MIN as i128 {
        None
    } else {
        Some(v as i64)
    }
}

/// Convert a computed upper bound back: anything above `i64::MAX`
/// (including the `+∞` sentinel) is unbounded above.
fn iv_from_hi(v: i128) -> Option<i64> {
    if v > i64::MAX as i128 {
        None
    } else {
        Some(v as i64)
    }
}

/// Wrap a computed interval, collapsing results that fall entirely
/// outside the `i64` domain to `Top` (they cannot be represented).
fn iv_lat(v: IVal) -> IntervalLat {
    if v.lo > v.hi || v.lo > i64::MAX as i128 || v.hi < i64::MIN as i128 {
        return IntervalLat::Top;
    }
    IntervalLat::Interval {
        lo: iv_from_lo(v.lo),
        hi: iv_from_hi(v.hi),
    }
}

fn iv_of(lat: &IntervalLat) -> Option<IVal> {
    match lat {
        IntervalLat::Interval { lo, hi } => Some(IVal {
            lo: iv_lo(*lo),
            hi: iv_hi(*hi),
        }),
        IntervalLat::Top => None,
    }
}

/// The `{0}`/`{1}`/`{0,1}` truth-value interval used for comparisons
/// and logical operators.
fn iv_bool01(lo: i128, hi: i128) -> IVal {
    IVal { lo, hi }
}

/// Truthiness of an interval: `{0}` when the interval is exactly
/// `[0,0]`, `{1}` when it excludes zero, `{0,1}` otherwise.
fn iv_truth(v: IVal) -> IVal {
    if v.lo == 0 && v.hi == 0 {
        iv_bool01(0, 0)
    } else if v.lo <= 0 && v.hi >= 0 {
        iv_bool01(0, 1)
    } else {
        iv_bool01(1, 1)
    }
}

/// Logical not of a lattice element: `Top` maps to `{0,1}` (some
/// value could be falsy, some truthy).
fn iv_not(lat: &IntervalLat) -> IntervalLat {
    match iv_of(lat) {
        None => iv_lat(iv_bool01(0, 1)),
        Some(v) => {
            let t = iv_truth(v);
            iv_lat(iv_bool01(1 - t.hi, 1 - t.lo))
        }
    }
}

/// Multiply two bounds, handling infinity sentinels. `0 * ±∞` is `0`
/// — the only case where an infinite operand does not make the
/// product unbounded, and it keeps endpoint hulls exact for intervals
/// like `[-1, 0] * [0, ∞)`.
fn iv_mul_b(x: i128, y: i128) -> i128 {
    if x == 0 || y == 0 {
        return 0;
    }
    let inf = |v: i128| v == NEG_INF || v == POS_INF;
    if inf(x) || inf(y) {
        let sign = |v: i128| {
            if v == NEG_INF || v < 0 {
                -1i128
            } else {
                1i128
            }
        };
        return if sign(x) * sign(y) > 0 {
            POS_INF
        } else {
            NEG_INF
        };
    }
    x.saturating_mul(y)
}

/// Divide a (possibly infinite) numerator by a finite nonzero
/// denominator bound.
fn iv_div_b(n: i128, d: i128) -> i128 {
    if n == NEG_INF {
        return if d > 0 { NEG_INF } else { POS_INF };
    }
    if n == POS_INF {
        return if d > 0 { POS_INF } else { NEG_INF };
    }
    n / d
}

/// Interval arithmetic for `+`/`-`/`*`/`/`/`%` over two operand
/// intervals; `None` operand intervals (`Top`) collapse arithmetic
/// to `Top`.
fn iv_arith(op: BinOp, a: Option<IVal>, b: Option<IVal>) -> IntervalLat {
    let (Some(a), Some(b)) = (a, b) else {
        return IntervalLat::Top;
    };
    match op {
        BinOp::Add => iv_lat(IVal {
            lo: a.lo.saturating_add(b.lo),
            hi: a.hi.saturating_add(b.hi),
        }),
        BinOp::Sub => iv_lat(IVal {
            lo: a.lo.saturating_sub(b.hi),
            hi: a.hi.saturating_sub(b.lo),
        }),
        BinOp::Mul => {
            let xs = [a.lo, a.hi];
            let ys = [b.lo, b.hi];
            let mut vals = [NEG_INF; 4];
            let mut i = 0;
            for &x in &xs {
                for &y in &ys {
                    vals[i] = iv_mul_b(x, y);
                    i += 1;
                }
            }
            iv_lat(IVal {
                lo: *vals.iter().min().unwrap(),
                hi: *vals.iter().max().unwrap(),
            })
        }
        BinOp::Div => {
            // Divisor must be finite and exclude zero; an infinite or
            // zero-containing divisor makes the result unbounded.
            if b.lo == NEG_INF || b.hi == POS_INF || (b.lo <= 0 && b.hi >= 0) {
                return IntervalLat::Top;
            }
            let ds = [b.lo, b.hi];
            let ns = [a.lo, a.hi];
            let mut vals = [NEG_INF; 4];
            let mut i = 0;
            for &n in &ns {
                for &d in &ds {
                    vals[i] = iv_div_b(n, d);
                    i += 1;
                }
            }
            iv_lat(IVal {
                lo: *vals.iter().min().unwrap(),
                hi: *vals.iter().max().unwrap(),
            })
        }
        BinOp::Rem => {
            // |a % b| < |b|; requires a finite nonzero divisor.
            if b.lo == NEG_INF || b.hi == POS_INF || (b.lo <= 0 && b.hi >= 0) {
                return IntervalLat::Top;
            }
            let m =
                b.lo.abs()
                    .max(b.hi.abs())
                    .saturating_sub(1)
                    .min(i64::MAX as i128);
            iv_lat(IVal { lo: -m, hi: m })
        }
        _ => unreachable!("iv_arith called with non-arithmetic operator"),
    }
}

/// Interval result of a comparison or logical operator: always a
/// `{0}`/`{1}`/`{0,1}` sublattice of the booleans.
fn iv_compare(op: BinOp, a: Option<IVal>, b: Option<IVal>) -> IntervalLat {
    let result = |lo: i128, hi: i128| iv_lat(iv_bool01(lo, hi));
    let (Some(a), Some(b)) = (a, b) else {
        return result(0, 1);
    };
    match op {
        BinOp::Eq => {
            if a.lo == b.lo && a.hi == b.hi {
                result(1, 1)
            } else if a.hi < b.lo || b.hi < a.lo {
                result(0, 0)
            } else {
                result(0, 1)
            }
        }
        BinOp::Ne => {
            if a.lo == b.lo && a.hi == b.hi {
                result(0, 0)
            } else if a.hi < b.lo || b.hi < a.lo {
                result(1, 1)
            } else {
                result(0, 1)
            }
        }
        BinOp::Lt => {
            if a.hi < b.lo {
                result(1, 1)
            } else if a.lo >= b.hi {
                result(0, 0)
            } else {
                result(0, 1)
            }
        }
        BinOp::Le => {
            if a.hi <= b.lo {
                result(1, 1)
            } else if a.lo > b.hi {
                result(0, 0)
            } else {
                result(0, 1)
            }
        }
        BinOp::Gt => {
            if a.lo > b.hi {
                result(1, 1)
            } else if a.hi <= b.lo {
                result(0, 0)
            } else {
                result(0, 1)
            }
        }
        BinOp::Ge => {
            if a.lo >= b.hi {
                result(1, 1)
            } else if a.hi < b.lo {
                result(0, 0)
            } else {
                result(0, 1)
            }
        }
        _ => unreachable!("iv_compare called with non-comparison operator"),
    }
}

/// Evaluate an [`Expr`] under an interval environment. Mirrors
/// [`Expr::eval`]: returns `Top` when any leaf is unknown or an
/// operator cannot be bounded (non-integer operand, division by a
/// possibly-zero or infinite divisor, result outside the `i64`
/// domain).
impl Expr {
    pub(crate) fn eval_interval(&self, env: &HashMap<String, IntervalLat>) -> IntervalLat {
        match self {
            Expr::Const(c) => match c {
                ConstValue::Int(i) => IntervalLat::Interval {
                    lo: Some(*i),
                    hi: Some(*i),
                },
                ConstValue::Bool(b) => IntervalLat::Interval {
                    lo: Some(*b as i64),
                    hi: Some(*b as i64),
                },
                ConstValue::Str(_) | ConstValue::Null | ConstValue::Undefined => IntervalLat::Top,
            },
            Expr::Variant(_) => IntervalLat::Top,
            Expr::Var(u) => env.get(u).cloned().unwrap_or(IntervalLat::Top),
            Expr::Unary { op, expr } => {
                let v = expr.eval_interval(env);
                match op {
                    UnOp::Neg => match iv_of(&v) {
                        None => IntervalLat::Top,
                        Some(iv) => iv_lat(IVal {
                            lo: iv.hi.checked_neg().unwrap_or(NEG_INF),
                            hi: iv.lo.checked_neg().unwrap_or(POS_INF),
                        }),
                    },
                    UnOp::Not => iv_not(&v),
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let l = lhs.eval_interval(env);
                let r = rhs.eval_interval(env);
                let lo = iv_of(&l);
                let ro = iv_of(&r);
                match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        iv_arith(*op, lo, ro)
                    }
                    BinOp::And | BinOp::Or => {
                        let ta = lo.map(iv_truth).unwrap_or_else(|| iv_bool01(0, 1));
                        let tb = ro.map(iv_truth).unwrap_or_else(|| iv_bool01(0, 1));
                        let is_zero = |v: IVal| v.lo == 0 && v.hi == 0;
                        let is_one = |v: IVal| v.lo == 1 && v.hi == 1;
                        let res = match op {
                            BinOp::And => {
                                if is_zero(ta) || is_zero(tb) {
                                    iv_bool01(0, 0)
                                } else if is_one(ta) && is_one(tb) {
                                    iv_bool01(1, 1)
                                } else {
                                    iv_bool01(0, 1)
                                }
                            }
                            _ => {
                                if is_one(ta) || is_one(tb) {
                                    iv_bool01(1, 1)
                                } else if is_zero(ta) && is_zero(tb) {
                                    iv_bool01(0, 0)
                                } else {
                                    iv_bool01(0, 1)
                                }
                            }
                        };
                        iv_lat(res)
                    }
                    _ => iv_compare(*op, lo, ro),
                }
            }
        }
    }
}

/// Whether an interval-evaluated guard is definitely falsy: exactly
/// the `{0}` interval.
fn interval_is_zero(v: &IntervalLat) -> bool {
    matches!(
        v,
        IntervalLat::Interval {
            lo: Some(0),
            hi: Some(0)
        }
    )
}

/// Per-block interval environments for a function CFG: the widened
/// fixpoint `in`/`out` environments plus the reachable-block mask.
struct IntervalEnvs {
    ins: Vec<HashMap<String, IntervalLat>>,
    outs: Vec<HashMap<String, IntervalLat>>,
    reachable: Vec<bool>,
}

/// Lattice join (may-analysis union, as the interval hull) of two
/// per-variable environments. A variable absent from either side is
/// `Top`, so it joins to `Top`.
fn interval_env_join(
    a: &HashMap<String, IntervalLat>,
    b: &HashMap<String, IntervalLat>,
) -> HashMap<String, IntervalLat> {
    let mut out = a.clone();
    for (var, vb) in b {
        out.entry(var.clone())
            .and_modify(|va| *va = interval_lat_join(va, vb))
            .or_insert_with(|| IntervalLat::Top);
    }
    // Variables present in `a` but absent from `b` join with `Top`.
    for var in a.keys() {
        if !b.contains_key(var) {
            out.insert(var.clone(), IntervalLat::Top);
        }
    }
    out
}

/// Hull join of two lattice elements.
fn interval_lat_join(a: &IntervalLat, b: &IntervalLat) -> IntervalLat {
    match (a, b) {
        (IntervalLat::Top, _) | (_, IntervalLat::Top) => IntervalLat::Top,
        (
            IntervalLat::Interval { lo: alo, hi: ahi },
            IntervalLat::Interval { lo: blo, hi: bhi },
        ) => IntervalLat::Interval {
            // `None` is the unbounded side and always wins the hull.
            lo: match (alo, blo) {
                (None, _) | (_, None) => None,
                (Some(x), Some(y)) => Some((*x).min(*y)),
            },
            hi: match (ahi, bhi) {
                (None, _) | (_, None) => None,
                (Some(x), Some(y)) => Some((*x).max(*y)),
            },
        },
    }
}

/// Widening step for the fixpoint: bounds that grow past the
/// previous iteration's bounds jump straight to infinity, which keeps
/// the iteration finite (each variable's bounds can only move
/// outward, and only once). The result always covers the old
/// environment.
fn interval_env_widen(
    old: &HashMap<String, IntervalLat>,
    new: &HashMap<String, IntervalLat>,
) -> HashMap<String, IntervalLat> {
    let mut out = old.clone();
    for (var, lat) in new {
        let widened = match (old.get(var), lat) {
            // `Top` is absorbing: once a variable is `Top` it stays
            // `Top`, and a `Top` join result stays `Top`.
            (Some(IntervalLat::Top), _) | (_, IntervalLat::Top) => IntervalLat::Top,
            (
                Some(IntervalLat::Interval { lo: olo, hi: ohi }),
                IntervalLat::Interval { lo: nlo, hi: nhi },
            ) => IntervalLat::Interval {
                lo: if iv_lo(*nlo) < iv_lo(*olo) {
                    None
                } else {
                    *olo
                },
                hi: if iv_hi(*nhi) > iv_hi(*ohi) {
                    None
                } else {
                    *ohi
                },
            },
            (_, lat) => lat.clone(),
        };
        out.insert(var.clone(), widened);
    }
    out
}

/// Tighten `var`'s lower bound to at least `bound` (an `i128` so
/// `i64::MIN - 1`-style edges stay representable). Returns `false`
/// when the bound lies entirely above the `i64` domain — the refined
/// environment is empty and the edge is infeasible.
fn refine_lo(env: &mut HashMap<String, IntervalLat>, var: &str, bound: i128) -> bool {
    if bound > i64::MAX as i128 {
        return false;
    }
    let candidate = if bound < i64::MIN as i128 {
        None
    } else {
        Some(bound as i64)
    };
    tighten(env, var, candidate, true)
}

/// Tighten `var`'s upper bound to at most `bound`. Mirrors
/// [`refine_lo`].
fn refine_hi(env: &mut HashMap<String, IntervalLat>, var: &str, bound: i128) -> bool {
    if bound < i64::MIN as i128 {
        return false;
    }
    let candidate = if bound > i64::MAX as i128 {
        None
    } else {
        Some(bound as i64)
    };
    tighten(env, var, candidate, false)
}

/// Apply one bound to `var`'s interval (`is_lo` selects the side).
/// `None` bounds are the unbounded side. Returns `false` when the
/// resulting interval is empty.
fn tighten(
    env: &mut HashMap<String, IntervalLat>,
    var: &str,
    bound: Option<i64>,
    is_lo: bool,
) -> bool {
    let cur = env.get(var).cloned().unwrap_or(IntervalLat::Top);
    let (mut lo, mut hi) = match cur {
        IntervalLat::Interval { lo, hi } => (iv_lo(lo), iv_hi(hi)),
        // `Top` refines to the all-integers interval — the guard
        // holding implies the operand is comparable.
        IntervalLat::Top => (NEG_INF, POS_INF),
    };
    let b = bound.map_or(if is_lo { NEG_INF } else { POS_INF }, |v| v as i128);
    if is_lo {
        lo = lo.max(b);
    } else {
        hi = hi.min(b);
    }
    if lo > hi {
        return false;
    }
    env.insert(
        var.to_string(),
        IntervalLat::Interval {
            lo: iv_from_lo(lo),
            hi: iv_from_hi(hi),
        },
    );
    true
}

/// Comparison operator with operands swapped (`a < b` becomes `b > a`).
pub fn swap_cmp(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        other => other,
    }
}

/// Comparison operator negated (`!(a < b)` is `a >= b`).
fn negate_cmp(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Ge,
        BinOp::Le => BinOp::Gt,
        BinOp::Gt => BinOp::Le,
        BinOp::Ge => BinOp::Lt,
        BinOp::Eq => BinOp::Ne,
        BinOp::Ne => BinOp::Eq,
        other => other,
    }
}

/// Tighten `var`'s bound on one side assuming `var <op> bound_iv`
/// holds, where `bound_iv` is the other operand's interval. `Lt`/`Le`
/// cap the upper bound (`v < n` ⇒ `v ≤ n.hi - 1`), `Gt`/`Ge` raise the
/// lower bound symmetrically, and `Eq` confines `var` to the operand
/// interval. `Ne` and non-comparison operators cannot tighten; a `Top`
/// operand carries no information. Returns `false` when the
/// refinement empties the interval (infeasible edge).
fn refine_cmp_side(
    env: &mut HashMap<String, IntervalLat>,
    op: BinOp,
    var: &str,
    bound_iv: &IntervalLat,
) -> bool {
    let Some(iv) = iv_of(bound_iv) else {
        return true;
    };
    match op {
        BinOp::Lt => refine_hi(env, var, iv.hi.saturating_sub(1)),
        BinOp::Le => refine_hi(env, var, iv.hi),
        BinOp::Gt => refine_lo(env, var, iv.lo.saturating_add(1)),
        BinOp::Ge => refine_lo(env, var, iv.lo),
        BinOp::Eq => refine_lo(env, var, iv.lo) && refine_hi(env, var, iv.hi),
        // `!=` cannot be expressed in the interval domain.
        _ => true,
    }
}

/// Refine `env` assuming comparison `op` between `lhs`/`rhs` holds
/// (`positive`) or fails (`!positive`). `var <cmp> expr` constraints
/// tighten bounds from the other operand's interval evaluated under
/// `env` — a constant is the degenerate point interval, so
/// `var <cmp> const` is a special case. `var <cmp> var` refines both
/// sides independently against the *input* environment (each bound
/// derivation is sound on its own); anything else is ignored.
fn refine_cmp(
    env: &mut HashMap<String, IntervalLat>,
    op: BinOp,
    positive: bool,
    lhs: &Expr,
    rhs: &Expr,
) -> bool {
    if !matches!(
        op,
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
    ) {
        return true;
    }
    let op = if positive { op } else { negate_cmp(op) };
    let l_var = matches!(lhs, Expr::Var(_));
    let r_var = matches!(rhs, Expr::Var(_));
    if !l_var && !r_var {
        return true;
    }
    // Evaluate both operands before mutating `env` so `i < j` sees the
    // pre-refinement bounds on both sides.
    let l_iv = lhs.eval_interval(env);
    let r_iv = rhs.eval_interval(env);
    if l_var {
        let Expr::Var(v) = lhs else { unreachable!() };
        if !refine_cmp_side(env, op, v, &r_iv) {
            return false;
        }
    }
    if r_var {
        let Expr::Var(v) = rhs else { unreachable!() };
        if !refine_cmp_side(env, swap_cmp(op), v, &l_iv) {
            return false;
        }
    }
    true
}

/// Join two alternative refined environments (the two sides of a
/// disjunction). `None` marks an infeasible side; if both sides are
/// infeasible the disjunction itself is infeasible.
fn join_refinements(
    a: Option<HashMap<String, IntervalLat>>,
    b: Option<HashMap<String, IntervalLat>>,
) -> Option<HashMap<String, IntervalLat>> {
    match (a, b) {
        (None, None) => None,
        (Some(x), None) | (None, Some(x)) => Some(x),
        (Some(x), Some(y)) => Some(interval_env_join(&x, &y)),
    }
}

/// Refine `env` assuming `guard` holds, returning the refined
/// environment or `None` when the guard contradicts it (the edge is
/// infeasible). Conjunctions refine sequentially; a disjunction's
/// true edge joins the refinements of its two sides — the interval
/// hull keeps only bounds both sides agree on, but an infeasible
/// side drops out entirely, so `x < 0 || x > 10` under `x ∈ [0,10]`
/// proves the edge dead while `x > 5 || x > 3` still tightens `x`'s
/// lower bound.
fn refine_true(
    env: &HashMap<String, IntervalLat>,
    guard: &Expr,
) -> Option<HashMap<String, IntervalLat>> {
    match guard {
        Expr::Unary {
            op: UnOp::Not,
            expr,
        } => refine_false(env, expr),
        Expr::Binary {
            op: BinOp::And,
            lhs,
            rhs,
        } => refine_true(env, lhs).and_then(|e| refine_true(&e, rhs)),
        Expr::Binary {
            op: BinOp::Or,
            lhs,
            rhs,
        } => join_refinements(refine_true(env, lhs), refine_true(env, rhs)),
        Expr::Binary { op, lhs, rhs } => {
            let mut out = env.clone();
            refine_cmp(&mut out, *op, true, lhs, rhs).then_some(out)
        }
        _ => Some(env.clone()),
    }
}

/// Refine `env` assuming `guard` does *not* hold — the mirror of
/// [`refine_true`]: `a || b` false refines both sides sequentially,
/// `a && b` false joins the single-side failures.
fn refine_false(
    env: &HashMap<String, IntervalLat>,
    guard: &Expr,
) -> Option<HashMap<String, IntervalLat>> {
    match guard {
        Expr::Unary {
            op: UnOp::Not,
            expr,
        } => refine_true(env, expr),
        Expr::Binary {
            op: BinOp::Or,
            lhs,
            rhs,
        } => refine_false(env, lhs).and_then(|e| refine_false(&e, rhs)),
        Expr::Binary {
            op: BinOp::And,
            lhs,
            rhs,
        } => join_refinements(refine_false(env, lhs), refine_false(env, rhs)),
        Expr::Binary { op, lhs, rhs } => {
            let mut out = env.clone();
            refine_cmp(&mut out, *op, false, lhs, rhs).then_some(out)
        }
        _ => Some(env.clone()),
    }
}

/// Refine an interval environment along a guarded edge: assumes
/// `guard` holds and tightens the variable bounds it constrains.
/// Returns `None` when the guard contradicts the environment — the
/// edge is infeasible and contributes bottom to the join.
fn refine_interval_env(
    env: &HashMap<String, IntervalLat>,
    guard: &Expr,
) -> Option<HashMap<String, IntervalLat>> {
    refine_true(env, guard)
}

/// Evaluate a definition's summarized value under an interval
/// environment. Non-summarizable definitions (`value: None`) are
/// `Top`: calls and other opaque right-hand sides may produce any
/// value.
fn interval_transfer(def: &Definition, env: &HashMap<String, IntervalLat>) -> IntervalLat {
    match &def.value {
        Some(DefValue::Const(c)) => match c {
            ConstValue::Int(i) => IntervalLat::Interval {
                lo: Some(*i),
                hi: Some(*i),
            },
            ConstValue::Bool(b) => IntervalLat::Interval {
                lo: Some(*b as i64),
                hi: Some(*b as i64),
            },
            ConstValue::Str(_) | ConstValue::Null | ConstValue::Undefined => IntervalLat::Top,
        },
        Some(DefValue::Var(u)) => env.get(u).cloned().unwrap_or(IntervalLat::Top),
        Some(DefValue::Expr(e)) => e.eval_interval(env),
        Some(DefValue::Variant(_)) => IntervalLat::Top,
        None => IntervalLat::Top,
    }
}

/// Blocks that lie on a cycle (can reach themselves through
/// successors). Only these need widening: an acyclic join's inputs
/// are all final once its predecessors settle, so widening there
/// would misread a late-arriving predecessor's bound as unbounded
/// growth — e.g. `let x = if c { 0 } else { 10 }` joins `[0,0]` and
/// `[10,10]` into `[0, +inf)` when the else block happens to be
/// numbered after the join.
fn blocks_on_cycle(func: &FunctionGraph) -> Vec<bool> {
    let mut on_cycle = vec![false; func.blocks.len()];
    for b in &func.blocks {
        let mut seen = HashSet::new();
        let mut stack: Vec<usize> = b.successors.clone();
        while let Some(s) = stack.pop() {
            if s == b.id {
                on_cycle[b.id] = true;
                break;
            }
            if seen.insert(s) {
                if let Some(sb) = func.blocks.get(s) {
                    stack.extend(sb.successors.iter().copied());
                }
            }
        }
    }
    on_cycle
}

/// Compute per-block interval environments (the widened fixpoint
/// half of [`interval_analysis`]).
fn interval_envs(func: &FunctionGraph) -> IntervalEnvs {
    let preds = predecessors(func);
    let reachable = reachable_blocks(func);
    let on_cycle = blocks_on_cycle(func);

    // Guarded edges refine the environment flowing along them:
    // `x > 5` on `p -> b` tightens `x`'s lower bound for `b`'s
    // contribution only. Multiple guards on one edge conjunct.
    let mut edge_guards: HashMap<(usize, usize), Vec<&Expr>> = HashMap::new();
    for b in &func.branches {
        edge_guards
            .entry((b.from, b.to))
            .or_default()
            .push(&b.guard);
    }

    let mut ins: Vec<HashMap<String, IntervalLat>> = vec![HashMap::new(); func.blocks.len()];
    let mut outs: Vec<HashMap<String, IntervalLat>> = vec![HashMap::new(); func.blocks.len()];
    // An empty environment reads as "every variable is `Top`", which
    // is the *top* element — the wrong identity for a may-analysis
    // join (it would poison every join with `Top` before the
    // predecessor has run once). Track which blocks have produced an
    // environment and skip the rest: they contribute bottom (no
    // paths) until their first transfer.
    let mut computed = vec![false; func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            if !reachable[block.id] {
                continue;
            }
            // Join predecessor exits; a block with no computed
            // predecessors keeps an empty (all-`Top`) environment.
            let mut raw_in: Option<HashMap<String, IntervalLat>> = None;
            for &p in &preds[block.id] {
                if !reachable[p] || !computed[p] {
                    continue;
                }
                let mut edge_env = outs[p].clone();
                if let Some(gs) = edge_guards.get(&(p, block.id)) {
                    let mut feasible = true;
                    for g in gs {
                        match refine_interval_env(&edge_env, g) {
                            Some(e) => edge_env = e,
                            None => {
                                feasible = false;
                                break;
                            }
                        }
                    }
                    // An infeasible edge contributes bottom: it is
                    // skipped entirely rather than joined as `Top`.
                    if !feasible {
                        continue;
                    }
                }
                raw_in = Some(match raw_in {
                    None => edge_env,
                    Some(acc) => interval_env_join(&acc, &edge_env),
                });
            }
            let new_in = match raw_in {
                None => HashMap::new(),
                // Widen only at cycle blocks: elsewhere the join is
                // already the least fixpoint once predecessors
                // settle, and widening would turn a late-arriving
                // bound into infinity (see `blocks_on_cycle`).
                Some(raw) if on_cycle[block.id] => interval_env_widen(&ins[block.id], &raw),
                Some(raw) => raw,
            };
            let mut new_out = new_in.clone();
            for stmt in &block.statements {
                for def in &stmt.defs {
                    new_out.insert(def.variable.clone(), interval_transfer(def, &new_out));
                }
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
            computed[block.id] = true;
        }
    }

    IntervalEnvs {
        ins,
        outs,
        reachable,
    }
}

/// A variable use whose integer interval is bounded on at least one
/// side on every path reaching it (roadmap 2.2 interval analysis).
/// Point intervals (`lo == hi`) are omitted — `constant_propagation`
/// already reports those as constants.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IntervalFact {
    /// Function containing the use.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// Lower bound of the interval (`None` = unbounded below).
    pub lo: Option<i64>,
    /// Upper bound of the interval (`None` = unbounded above).
    pub hi: Option<i64>,
}

/// Run interval analysis over a function CFG.
///
/// Forward may-analysis over the per-variable interval lattice
/// {range, top} with widening at joins (bounds that keep growing jump
/// to infinity, guaranteeing termination). Transfers reuse the
/// frontend-summarized [`Definition::value`] trees via
/// [`Expr::eval_interval`]; non-summarizable definitions are `Top`.
/// Reports each use whose variable has a non-degenerate interval —
/// at least one finite bound or an all-integers range.
pub fn interval_analysis(func: &FunctionGraph) -> Vec<IntervalFact> {
    let IntervalEnvs { ins, reachable, .. } = interval_envs(func);

    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = ins[block.id].clone();
        for stmt in &block.statements {
            for u in &stmt.uses {
                if let Some(IntervalLat::Interval { lo, hi }) = env.get(&u.variable) {
                    // Skip point intervals — constant propagation
                    // already covers exact values.
                    if lo.is_some() && lo == hi {
                        continue;
                    }
                    results.push(IntervalFact {
                        function: func.name.clone(),
                        variable: u.variable.clone(),
                        use_pos: u.pos,
                        lo: *lo,
                        hi: *hi,
                    });
                }
            }
            for def in &stmt.defs {
                env.insert(def.variable.clone(), interval_transfer(def, &env));
            }
        }
    }

    results
}

/// Tighter of two optional lower bounds (`None` = unbounded below).
fn opt_lo_tighten(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (x, None) => x,
        (None, y) => y,
    }
}

/// Tighter of two optional upper bounds (`None` = unbounded above).
fn opt_hi_tighten(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, None) => x,
        (None, y) => y,
    }
}

/// Blocks forming a recorded loop's body region: forward-reachable
/// from `body` and able to reach `latch`. This excludes the header
/// (bounds evaluate once, before the pattern binding) and the
/// exit/post-loop continuation — the induction variable is scoped to
/// the loop body. Out-of-range ids yield an empty region.
fn loop_region(func: &FunctionGraph, region: &LoopRegion) -> Vec<bool> {
    let n = func.blocks.len();
    let mut fwd = vec![false; n];
    let mut stack = vec![region.body];
    while let Some(b) = stack.pop() {
        if b >= n || fwd[b] {
            continue;
        }
        fwd[b] = true;
        stack.extend(func.blocks[b].successors.iter().copied());
    }
    let preds = predecessors(func);
    let mut bwd = vec![false; n];
    let mut stack = vec![region.latch];
    while let Some(b) = stack.pop() {
        if b >= n || bwd[b] {
            continue;
        }
        bwd[b] = true;
        stack.extend(preds[b].iter().copied());
    }
    (0..n).map(|i| fwd[i] && bwd[i]).collect()
}

/// The induction variable's interval implied by its recorded range
/// bounds alone, evaluated under `env` (the header exit environment).
/// Ascending (`descending == false`): `start` contributes its lower
/// bound (`i >= start`); `end` contributes `end.hi` for inclusive
/// ranges and `end.hi - 1` for exclusive ones (`i < end` over
/// integers). Descending inverts the roles: `start` bounds the upper
/// side and `end` the lower side (`i > end` → `i >= end.lo + 1`,
/// `i >= end` → `i >= end.lo`). `None` bounds and `Top` evaluations
/// leave that side unbounded. Returns `None` when the bounds prove
/// the loop body unreachable (empty range).
fn induction_bound_interval(
    ind: &LoopInduction,
    env: &HashMap<String, IntervalLat>,
) -> Option<(Option<i64>, Option<i64>)> {
    let lat = |e: &Option<Expr>| e.as_ref().map(|e| e.eval_interval(env));
    let lo = match lat(&ind.start) {
        Some(IntervalLat::Interval { lo, .. }) => lo,
        _ => None,
    };
    let end_hi = match lat(&ind.end) {
        Some(IntervalLat::Interval { hi, .. }) => hi,
        _ => None,
    };
    // Point-interval bounds prove an empty range: `a..b` with
    // a >= b (or a == b inclusive-off) never iterates.
    let point = |l: &Option<Expr>| -> Option<i64> {
        match lat(l) {
            Some(IntervalLat::Interval {
                lo: Some(l),
                hi: Some(h),
            }) if l == h => Some(l),
            _ => None,
        }
    };
    if ind.descending {
        // Descending: `start` bounds the upper side (`i <= start`),
        // `end` the lower side (`i > end` exclusive / `i >= end`
        // inclusive → `i >= end.lo + 1` / `i >= end.lo`).
        if let (Some(s), Some(e)) = (point(&ind.start), point(&ind.end)) {
            if s < e || (s == e && !ind.inclusive) {
                return None;
            }
        }
        let hi = match lat(&ind.start) {
            Some(IntervalLat::Interval { hi, .. }) => hi,
            _ => None,
        };
        let end_lo = match lat(&ind.end) {
            Some(IntervalLat::Interval { lo, .. }) => lo,
            _ => None,
        };
        let lo = match (ind.inclusive, end_lo) {
            (true, l) => l,
            // `i > i64::MAX` is unsatisfiable — `checked_add` fails
            // and the whole induction is skipped as empty.
            (false, Some(l)) => Some(l.checked_add(1)?),
            (false, None) => None,
        };
        return Some((lo, hi));
    }
    if let (Some(s), Some(e)) = (point(&ind.start), point(&ind.end)) {
        if s > e || (s == e && !ind.inclusive) {
            return None;
        }
    }
    let hi = match (ind.inclusive, end_hi) {
        (true, h) => h,
        // `i < i64::MIN` is unsatisfiable — `checked_sub` fails and
        // the whole induction is skipped as empty.
        (false, Some(h)) => Some(h.checked_sub(1)?),
        (false, None) => None,
    };
    Some((lo, hi))
}

/// Run induction-bound analysis over a function CFG (capability X10
/// consumer slice).
///
/// For each [`LoopInduction`] annotation with recorded region ids,
/// refines the induction variable's interval at each recorded use
/// inside the loop body: the widened interval environment says
/// `i ∈ [start, ∞)`, while the range bounds say `i ∈ [start, end)`
/// (or `..=`). The reported interval is the intersection, and only
/// uses where the intersection is strictly tighter than the
/// environment are reported — reusing [`IntervalFact`] as the result
/// shape. Inductions are skipped when the variable is redefined
/// inside the region (shadowing kills the refinement conservatively)
/// or when the bounds prove an empty range.
pub fn induction_bounds(func: &FunctionGraph) -> Vec<IntervalFact> {
    if func.inductions.is_empty() {
        return Vec::new();
    }
    let IntervalEnvs {
        ins,
        outs,
        reachable,
        ..
    } = interval_envs(func);

    let mut results = Vec::new();
    for ind in &func.inductions {
        let Some(region) = ind.region else {
            continue;
        };
        if region.header >= func.blocks.len()
            || region.body >= func.blocks.len()
            || region.latch >= func.blocks.len()
            || region.exit >= func.blocks.len()
        {
            continue;
        }
        let in_region = loop_region(func, &region);
        if !in_region.iter().any(|&r| r) {
            continue;
        }
        // Exactly one definition of the variable may exist in the
        // region — the `for` pattern binding itself. Any other def
        // (shadowing `let`, nested loop re-binding the same name)
        // makes the refinement unsound, so skip the induction.
        let mut defs = 0usize;
        for (i, &r) in in_region.iter().enumerate() {
            if !r {
                continue;
            }
            for stmt in &func.blocks[i].statements {
                for def in &stmt.defs {
                    if def.variable == ind.var {
                        defs += 1;
                    }
                }
            }
        }
        if defs != 1 {
            continue;
        }
        let Some((blo, bhi)) = induction_bound_interval(ind, &outs[region.header]) else {
            continue;
        };
        if blo.is_none() && bhi.is_none() {
            continue;
        }
        for block in &func.blocks {
            // The header is excluded: range bounds are evaluated
            // there once, before the pattern binding — and for
            // while-style loops (Go `for i := a; i < b; i++`) the
            // header *is* the condition block on the cycle, where
            // the induction variable legitimately exceeds the end
            // bound (that is how the loop exits).
            if !in_region[block.id] || block.id == region.header || !reachable[block.id] {
                continue;
            }
            let mut env = ins[block.id].clone();
            for stmt in &block.statements {
                for u in &stmt.uses {
                    if u.variable != ind.var {
                        continue;
                    }
                    let (elo, ehi) = match env.get(&ind.var) {
                        Some(IntervalLat::Interval { lo, hi }) => (*lo, *hi),
                        _ => (None, None),
                    };
                    let rlo = opt_lo_tighten(elo, blo);
                    let rhi = opt_hi_tighten(ehi, bhi);
                    if (rlo, rhi) == (elo, ehi) {
                        continue;
                    }
                    results.push(IntervalFact {
                        function: func.name.clone(),
                        variable: ind.var.clone(),
                        use_pos: u.pos,
                        lo: rlo,
                        hi: rhi,
                    });
                }
                for def in &stmt.defs {
                    env.insert(def.variable.clone(), interval_transfer(def, &env));
                }
            }
        }
    }
    results
}

/// Extract the constant positive step `k` from a region update
/// definition's spelled-out `var <op> e` value — `i + k`/`k + i`
/// ascending, `i - k` descending. Mirrors the producer-side step
/// gate; `None` when the def carries no summarizable step (e.g.
/// Python `range` pattern bindings, Rust `for` pattern defs),
/// which skips the induction.
fn induction_step(value: &Option<DefValue>, var: &str, descending: bool) -> Option<i64> {
    let Some(DefValue::Expr(Expr::Binary { op, lhs, rhs })) = value else {
        return None;
    };
    let pos = |e: &Expr| match e {
        Expr::Const(ConstValue::Int(k)) if *k > 0 => Some(*k),
        _ => None,
    };
    let var_side = |e: &Expr| matches!(e, Expr::Var(v) if v == var);
    if descending {
        if *op == BinOp::Sub && var_side(lhs) {
            pos(rhs)
        } else {
            None
        }
    } else if *op == BinOp::Add {
        if var_side(lhs) {
            pos(rhs)
        } else if var_side(rhs) {
            pos(lhs)
        } else {
            None
        }
    } else {
        None
    }
}

/// The constant positive step of an induction's update —
/// [`LoopInduction::step`] when the producer recorded it (Python
/// `range` and Rust `for` pattern bindings carry no spelled-out
/// `var <op> e` value), else extracted from the region's single
/// definition via [`induction_step`]. `None` when the step is
/// unmodeled (non-constant, nonlinear, or ambiguous defs).
fn induction_region_step(func: &FunctionGraph, ind: &LoopInduction) -> Option<i64> {
    if let Some(k) = ind.step {
        return Some(k);
    }
    let region = ind.region?;
    let n = func.blocks.len();
    if region.header >= n || region.body >= n || region.latch >= n || region.exit >= n {
        return None;
    }
    // Exactly one definition of the variable may exist in the
    // region — the same guard as `induction_bounds`; collecting
    // the def also yields the step shape.
    let in_region = loop_region(func, &region);
    let mut defs = 0usize;
    let mut found = None;
    for (i, &r) in in_region.iter().enumerate() {
        if !r {
            continue;
        }
        for (si, stmt) in func.blocks[i].statements.iter().enumerate() {
            for d in &stmt.defs {
                if d.variable == ind.var {
                    defs += 1;
                    found = Some((i, si, d));
                }
            }
        }
    }
    if defs != 1 {
        return None;
    }
    induction_step(&found?.2.value, &ind.var, ind.descending)
}

/// `bound + delta` clamped to the `i64` domain: `None` (unbounded)
/// stays unbounded; finite overflow degrades to unbounded.
fn iv_bound_add(bound: Option<i64>, delta: i128) -> Option<i64> {
    let v = bound?;
    let r = v as i128 + delta;
    if r < i64::MIN as i128 || r > i64::MAX as i128 {
        None
    } else {
        Some(r as i64)
    }
}

/// Widening step for the single-variable exit-value track, mirroring
/// [`interval_env_widen`]: a bound that grows past the previous
/// iteration's bound jumps to unbounded.
fn interval_lat_widen(old: &IntervalLat, new: &IntervalLat) -> IntervalLat {
    match (old, new) {
        (IntervalLat::Top, _) | (_, IntervalLat::Top) => IntervalLat::Top,
        (
            IntervalLat::Interval { lo: olo, hi: ohi },
            IntervalLat::Interval { lo: nlo, hi: nhi },
        ) => IntervalLat::Interval {
            lo: if iv_lo(*nlo) < iv_lo(*olo) {
                None
            } else {
                *olo
            },
            hi: if iv_hi(*nhi) > iv_hi(*ohi) {
                None
            } else {
                *ohi
            },
        },
    }
}

/// The induction variable's interval immediately after the loop on
/// the guard-failure edge. Ascending: `i < end` exits with `i >=
/// end`, `i <= end` with `i > end`; descending inverts
/// (`i > end` → `i <= end`, `i >= end` → `i < end`). The overshoot
/// side is bounded by the last in-body value plus the constant step
/// (`end.hi - 1 + k` exclusive / `end.hi + k` inclusive ascending;
/// mirrored descending). An empty-range induction exits with the
/// start value instead. `env` is the header exit environment, the
/// same one [`induction_bound_interval`] evaluates bounds under.
fn induction_exit_interval(
    ind: &LoopInduction,
    step: i64,
    env: &HashMap<String, IntervalLat>,
) -> Option<(Option<i64>, Option<i64>)> {
    let lat = |e: &Option<Expr>| e.as_ref().map(|e| e.eval_interval(env));
    if induction_bound_interval(ind, env).is_none() {
        // The body never runs: the variable keeps its start value.
        return match lat(&ind.start) {
            Some(IntervalLat::Interval { lo, hi }) => Some((lo, hi)),
            _ => None,
        };
    }
    let (elo, ehi) = match lat(&ind.end) {
        Some(IntervalLat::Interval { lo, hi }) => (lo, hi),
        _ => return None,
    };
    let k = step as i128;
    if ind.descending {
        // Exclusive `i > end` → exit `i <= end`; inclusive `i >= end`
        // → exit `i < end` → `i <= end - 1`.
        let hi = if ind.inclusive {
            iv_bound_add(ehi, -1)
        } else {
            ehi
        };
        // Last in-body value is `>= end.lo + 1` (exclusive) /
        // `>= end.lo` (inclusive); the exit value is that minus `k`.
        let base = if ind.inclusive {
            elo
        } else {
            iv_bound_add(elo, 1)
        };
        Some((iv_bound_add(base, -k), hi))
    } else {
        // Exclusive `i < end` → exit `i >= end`; inclusive `i <= end`
        // → exit `i > end` → `i >= end + 1`.
        let lo = if ind.inclusive {
            iv_bound_add(elo, 1)
        } else {
            elo
        };
        // Last in-body value is `<= end.hi - 1` (exclusive) /
        // `<= end.hi` (inclusive); the exit value is that plus `k`.
        let base = if ind.inclusive {
            ehi
        } else {
            iv_bound_add(ehi, -1)
        };
        Some((lo, iv_bound_add(base, k)))
    }
}

/// Run induction-exit analysis over a function CFG (capability X10
/// exit-value slice — the consumer for the recorded
/// [`LoopRegion::exit`] ids).
///
/// For each [`LoopInduction`] whose region update carries a
/// constant positive step, computes the induction variable's
/// interval on the guard-failure exit edge and propagates it
/// forward from `region.exit` until the variable is redefined or
/// the CFG ends. Uses reached only through `break`-style edges keep
/// the in-body interval (the exit seed is hull-joined with the body
/// bound whenever a non-header reachable predecessor exists), and
/// results reuse [`IntervalFact`] — only strictly-tighter intervals
/// are reported, matching [`induction_bounds`]. Inductions whose
/// update def carries no constant step (Python `range` bindings,
/// Rust `for` patterns) or whose exit interval is fully unbounded
/// are skipped.
pub fn induction_exit_bounds(func: &FunctionGraph) -> Vec<IntervalFact> {
    if func.inductions.is_empty() {
        return Vec::new();
    }
    let IntervalEnvs {
        ins,
        outs,
        reachable,
        ..
    } = interval_envs(func);
    let preds = predecessors(func);
    let on_cycle = blocks_on_cycle(func);
    let n = func.blocks.len();

    let mut results = Vec::new();
    for ind in &func.inductions {
        let Some(region) = ind.region else {
            continue;
        };
        if region.header >= n || region.body >= n || region.latch >= n || region.exit >= n {
            continue;
        }
        if !reachable[region.exit] {
            continue;
        }
        let Some(step) = induction_region_step(func, ind) else {
            continue;
        };
        if step <= 0 {
            continue;
        }
        let Some((exit_lo, exit_hi)) = induction_exit_interval(ind, step, &outs[region.header])
        else {
            continue;
        };
        if exit_lo.is_none() && exit_hi.is_none() {
            continue;
        }

        // Seed the exit block: the guard-failure edge carries the
        // exit interval; any other reachable predecessor (break or
        // early-exit paths) carries the in-body interval instead.
        let mut seed = IntervalLat::Interval {
            lo: exit_lo,
            hi: exit_hi,
        };
        let has_early_exit = preds[region.exit]
            .iter()
            .any(|&p| p != region.header && p != region.latch && reachable[p]);
        if has_early_exit {
            if let Some((blo, bhi)) = induction_bound_interval(ind, &outs[region.header]) {
                seed = interval_lat_join(&seed, &IntervalLat::Interval { lo: blo, hi: bhi });
            }
        }

        // Forward-propagate the variable's interval from the exit
        // block: joins hull, cycle blocks widen (mirroring
        // `interval_envs`), and definitions transfer through
        // `interval_transfer` with the tracked value feeding the
        // right-hand side.
        let mut in_lat: Vec<Option<IntervalLat>> = vec![None; n];
        let mut out_lat: Vec<Option<IntervalLat>> = vec![None; n];
        in_lat[region.exit] = Some(seed);
        let mut work = vec![region.exit];
        let mut in_work = vec![false; n];
        in_work[region.exit] = true;
        while let Some(b) = work.pop() {
            in_work[b] = false;
            let Some(cur_in) = in_lat[b].clone() else {
                continue;
            };
            let mut cur = cur_in;
            let mut env = ins[b].clone();
            env.insert(ind.var.clone(), cur.clone());
            for stmt in &func.blocks[b].statements {
                for d in &stmt.defs {
                    if d.variable == ind.var {
                        let new = interval_transfer(d, &env);
                        env.insert(ind.var.clone(), new.clone());
                        cur = new;
                    } else {
                        env.insert(d.variable.clone(), interval_transfer(d, &env));
                    }
                }
            }
            out_lat[b] = Some(cur);
            for &s in &func.blocks[b].successors {
                if s >= n || !reachable[s] {
                    continue;
                }
                let joined = match (&in_lat[s], &out_lat[b]) {
                    (None, o) => o.clone(),
                    (Some(i), None) => Some(i.clone()),
                    (Some(i), Some(o)) => {
                        let j = interval_lat_join(i, o);
                        Some(if on_cycle[s] {
                            interval_lat_widen(i, &j)
                        } else {
                            j
                        })
                    }
                };
                if joined != in_lat[s] {
                    in_lat[s] = joined;
                    if !in_work[s] {
                        work.push(s);
                        in_work[s] = true;
                    }
                }
            }
        }

        // Report uses where the tracked interval is strictly tighter
        // than the standard environment's — the same rule as
        // `induction_bounds`.
        for (b, block) in func.blocks.iter().enumerate() {
            let Some(entry) = in_lat[b].clone() else {
                continue;
            };
            if !reachable[b] {
                continue;
            }
            let mut cur = entry;
            let mut env = ins[b].clone();
            for stmt in &block.statements {
                for u in &stmt.uses {
                    if u.variable != ind.var {
                        continue;
                    }
                    let (clo, chi) = match cur {
                        IntervalLat::Interval { lo, hi } => (lo, hi),
                        IntervalLat::Top => (None, None),
                    };
                    let (elo, ehi) = match env.get(&ind.var) {
                        Some(IntervalLat::Interval { lo, hi }) => (*lo, *hi),
                        _ => (None, None),
                    };
                    let rlo = opt_lo_tighten(elo, clo);
                    let rhi = opt_hi_tighten(ehi, chi);
                    if (rlo, rhi) == (elo, ehi) {
                        continue;
                    }
                    results.push(IntervalFact {
                        function: func.name.clone(),
                        variable: ind.var.clone(),
                        use_pos: u.pos,
                        lo: rlo,
                        hi: rhi,
                    });
                }
                for d in &stmt.defs {
                    if d.variable == ind.var {
                        env.insert(ind.var.clone(), cur.clone());
                        let new = interval_transfer(d, &env);
                        env.insert(ind.var.clone(), new.clone());
                        cur = new;
                    } else {
                        env.insert(d.variable.clone(), interval_transfer(d, &env));
                    }
                }
            }
        }
    }
    results
}

/// A loop's affine trip count when start, end, and step are all
/// constant (capability X10 trip-count slice). The count is the
/// number of iterations the induction variable takes through its
/// `start, start ± k, ...` sequence while the guard holds — exact
/// when the loop has no early exits (`break`, `return`, `throw`,
/// `goto` out), an upper bound otherwise.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TripCountFact {
    /// Function containing the loop.
    pub function: String,
    /// Induction variable name.
    pub variable: String,
    /// Source position of the loop.
    pub pos: SourcePos,
    /// Iteration count (`0` for empty ranges).
    pub count: i64,
    /// `true` when the loop guard is the only exit — `count` is then
    /// the exact dynamic iteration count. `false` marks an upper
    /// bound: an early `break`/`return`/`throw`/`goto` exit was
    /// detected in the loop region, or the region was not recorded.
    /// Defaults to `false` on payloads predating the flag.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exact: bool,
}

/// Point-integer evaluation of an [`Expr`] with no environment:
/// literals and constant-foldable arithmetic only — any variable
/// or unsummarizable subexpression yields `None`.
fn expr_point_int(e: &Expr) -> Option<i64> {
    if let Expr::Const(ConstValue::Int(i)) = e {
        return Some(*i);
    }
    match e.eval_interval(&HashMap::new()) {
        IntervalLat::Interval {
            lo: Some(lo),
            hi: Some(hi),
        } if lo == hi => Some(lo),
        _ => None,
    }
}

/// Iterations of `var = start; var <cmp> end; var ±= step` — the
/// affine sequence count. `i128` arithmetic keeps the span math
/// overflow-free; the result is `None` when it exceeds `i64`.
fn trip_count(start: i64, end: i64, step: i64, inclusive: bool, descending: bool) -> Option<i64> {
    debug_assert!(step > 0);
    let (s, e, k) = (start as i128, end as i128, step as i128);
    let span = if descending { s - e } else { e - s };
    if span < 0 {
        return Some(0);
    }
    let count = if inclusive {
        span / k + 1
    } else if span == 0 {
        0
    } else {
        (span + k - 1) / k
    };
    i64::try_from(count).ok()
}

/// `true` when the recorded loop region has an exit edge other than
/// the header's guard-failure edge to `region.exit` — a `break`,
/// `return`, `throw`, or `goto` leaving the loop early, which makes
/// any affine iteration count an upper bound rather than exact.
/// The loop body is the [`loop_region`] set plus the header and
/// latch; every successor edge leaving that set is an early exit
/// except the header's edge to `region.exit`. Out-of-range region
/// ids report `true` (exactness cannot be proven).
fn loop_has_early_exit(func: &FunctionGraph, region: &LoopRegion, reachable: &[bool]) -> bool {
    let n = func.blocks.len();
    if region.header >= n || region.body >= n || region.latch >= n || region.exit >= n {
        return true;
    }
    let mut inside = loop_region(func, region);
    inside[region.header] = true;
    inside[region.latch] = true;
    for b in 0..n {
        if !inside[b] || !reachable.get(b).copied().unwrap_or(false) {
            continue;
        }
        for &s in &func.blocks[b].successors {
            if s >= n || inside[s] {
                continue;
            }
            if b == region.header && s == region.exit {
                continue;
            }
            return true;
        }
    }
    false
}

/// Run trip-count analysis over a function CFG (capability X10
/// trip-count slice — the consumer completing the induction
/// arc begun by [`induction_bounds`]/[`induction_exit_bounds`]).
///
/// For each [`LoopInduction`] whose `start` and `end` summaries are
/// point integers and whose step is constant (producer-recorded
/// [`LoopInduction::step`] or the region update def via
/// [`induction_region_step`]), reports the affine iteration count.
/// Inductions with open bounds (`..`, `start..`), non-constant
/// bounds, or unmodeled steps are skipped. [`TripCountFact::exact`]
/// is `true` only when the loop guard is the sole exit — early
/// `break`/`return`/`throw`/`goto` exits make `count` an upper
/// bound on dynamic iterations.
pub fn trip_count_bounds(func: &FunctionGraph) -> Vec<TripCountFact> {
    let mut results = Vec::new();
    let reachable = reachable_blocks(func);
    for ind in &func.inductions {
        let (Some(start), Some(end)) = (
            ind.start.as_ref().and_then(expr_point_int),
            ind.end.as_ref().and_then(expr_point_int),
        ) else {
            continue;
        };
        let Some(step) = induction_region_step(func, ind) else {
            continue;
        };
        if step <= 0 {
            continue;
        }
        let Some(count) = trip_count(start, end, step, ind.inclusive, ind.descending) else {
            continue;
        };
        let exact = ind
            .region
            .is_some_and(|r| !loop_has_early_exit(func, &r, &reachable));
        results.push(TripCountFact {
            function: func.name.clone(),
            variable: ind.var.clone(),
            pos: ind.pos,
            count,
            exact,
        });
    }
    results
}

/// One error-path edge classified by reachability (capability X9
/// consumer slice — `docs/decisions/error-flow-edges.md`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ErrorPath {
    /// Function containing the edge.
    pub function: String,
    /// Source block of the error edge.
    pub from: usize,
    /// Destination block reached when the operation fails.
    pub to: usize,
    /// `to` is a recorded propagation exit, or one is reachable from
    /// `to` staying inside the error-only region — the error
    /// propagates out of the function (uncaught) rather than being
    /// absorbed by a handler that continues normally or exits via a
    /// normal `return`.
    pub reaches_exit: bool,
    /// Blocks reachable from `to` that no all-normal path from the
    /// function entry reaches (normal paths may not traverse any
    /// recorded error edge). Nonzero means part of the error region
    /// is reachable *only* via error flow — meaningful once precise
    /// catch-handler producers land; Rust `?` producers typically
    /// report 0 because the exit block is also normally reachable.
    pub error_only_blocks: usize,
}

/// Classify each recorded [`ErrorEdge`] by where its destination can
/// reach (X9 consumer slice).
///
/// For every error edge `from -> to` that is consistent with the CFG
/// (`to` is a recorded successor of `from` — inconsistent
/// annotations are skipped, which also guards against
/// `error_edges`/`successors` drift), the analysis reports:
///
/// - `reaches_exit`: whether `to` is a recorded propagation exit or
///   can reach one staying inside the error-only region — i.e. the
///   failure propagates out of the function rather than being
///   absorbed by a handler that merges back into normal flow or
///   exits normally (AUDIT-DF-010 + uncaught-propagation-exits).
/// - `error_only_blocks`: the size of the region reachable from `to`
///   that no path from the entry reaches while avoiding *all*
///   recorded error edges — the error-only tail.
///
/// Only frontends that populate [`FunctionGraph::error_edges`] produce
/// results (Rust `?` today); graphs without annotations return an
/// empty vector.
pub fn error_path_analysis(func: &FunctionGraph) -> Vec<ErrorPath> {
    if func.error_edges.is_empty() || func.blocks.is_empty() || func.entry >= func.blocks.len() {
        return Vec::new();
    }
    let n = func.blocks.len();
    let error_set: HashSet<(usize, usize)> =
        func.error_edges.iter().map(|e| (e.from, e.to)).collect();

    // Blocks reachable from the entry without traversing any error
    // edge — the "all-normal" region used for the error-only count.
    let mut normal = vec![false; n];
    let mut stack = vec![func.entry];
    normal[func.entry] = true;
    while let Some(b) = stack.pop() {
        for &s in &func.blocks[b].successors {
            if s < n && !normal[s] && !error_set.contains(&(b, s)) {
                normal[s] = true;
                stack.push(s);
            }
        }
    }

    // Group consistent annotations by (from, to): producers may
    // record several records for one CFG edge (per-call panic
    // records), and suppressibility is a property of the whole
    // group — a single non-panic contribution keeps the edge.
    let mut groups: BTreeMap<(usize, usize), Vec<&ErrorEdge>> = BTreeMap::new();
    for edge in &func.error_edges {
        if edge.from < n && edge.to < n && func.blocks[edge.from].successors.contains(&edge.to) {
            groups.entry((edge.from, edge.to)).or_default().push(edge);
        }
    }

    // Must-variant environments for panic-edge suppression (X9):
    // `unwrap`/`expect` are safe on `Option::Some`/`Result::Ok`,
    // `unwrap_err`/`expect_err` on `Option::None`/`Result::Err`.
    // Computed only when some edge group consists solely of recorded
    // panic calls — graphs without them skip the fixpoints entirely.
    let preds: [&dyn Fn(&VariantValue) -> bool; 4] = [
        &is_option_some,
        &is_result_ok,
        &is_option_none,
        &is_result_err,
    ];
    let needs_envs = groups.values().any(|records| {
        records
            .iter()
            .all(|e| e.panic_calls.as_ref().is_some_and(|c| !c.is_empty()))
    });
    let envs: Vec<NullFlow> = if needs_envs {
        preds.iter().map(|p| variant_envs(func, true, *p)).collect()
    } else {
        Vec::new()
    };

    let mut results = Vec::new();
    for ((from, to), records) in groups {
        // Suppress an edge only when *every* record is exclusively
        // panic-method calls and every call is proven safe: the
        // receiver must hold the call's safe variant on all paths
        // into `from` and must not be redefined inside the block
        // (the entry environment then still holds at the call).
        let suppressible = records.iter().all(|e| {
            e.panic_calls
                .as_ref()
                .is_some_and(|calls| !calls.is_empty())
        });
        if suppressible {
            let mut all_safe = true;
            'calls: for e in &records {
                for call in e.panic_calls.as_ref().unwrap() {
                    let Some(recv) = &call.receiver else {
                        all_safe = false;
                        break 'calls;
                    };
                    let indices: &[usize] = match call.method.as_str() {
                        "unwrap" | "expect" => &[0, 1],
                        "unwrap_err" | "expect_err" => &[2, 3],
                        _ => &[],
                    };
                    if indices.is_empty() {
                        all_safe = false;
                        break 'calls;
                    }
                    let safe = indices.iter().any(|&i| {
                        match call.pos {
                            // Statement-level envs: fold the block's
                            // definitions that textually precede the
                            // call into the entry environment, so
                            // `let x = Some(..); x.unwrap()` in one
                            // block proves safe while `x = None`
                            // earlier in the block disproves it.
                            Some(pos) => env_contains_at(
                                &envs[i].ins[from],
                                &func.blocks[from],
                                recv,
                                pos,
                                preds[i],
                            ),
                            // Older payloads without positions keep
                            // the conservative rule: any definition
                            // of the receiver inside the block
                            // invalidates the entry environment.
                            None => {
                                !func.blocks[from]
                                    .statements
                                    .iter()
                                    .flat_map(|s| &s.defs)
                                    .any(|d| &d.variable == recv)
                                    && envs[i].ins[from].contains(recv)
                            }
                        }
                    });
                    if !safe {
                        all_safe = false;
                        break 'calls;
                    }
                }
            }
            if all_safe {
                continue;
            }
        }
        // Region reachable from the error destination over all edges.
        let mut reach = vec![false; n];
        let mut stack = vec![to];
        reach[to] = true;
        while let Some(b) = stack.pop() {
            for &s in &func.blocks[b].successors {
                if s >= n || reach[s] {
                    continue;
                }
                reach[s] = true;
                stack.push(s);
            }
        }
        // `reaches_exit`: the destination is a recorded propagation
        // exit, or one is reachable from it staying inside the
        // error-only region — the error propagates out of the
        // function rather than being absorbed by a handler that
        // merges back into normal flow (AUDIT-DF-010) or exits via a
        // normal `return` (uncaught-propagation-exits decision).
        // Propagation exits that are also normally reachable (e.g. a
        // `raise` inside a `try` body caught by a sibling `except`)
        // cannot be counted: the search never enters normal blocks.
        let mut reaches_exit = false;
        {
            let mut seen = vec![false; n];
            let mut stack = vec![to];
            seen[to] = true;
            while let Some(b) = stack.pop() {
                if func.propagation_exits.contains(&b) {
                    reaches_exit = true;
                    break;
                }
                for &s in &func.blocks[b].successors {
                    if s >= n || seen[s] || normal[s] {
                        continue;
                    }
                    seen[s] = true;
                    stack.push(s);
                }
            }
        }
        let error_only_blocks = reach
            .iter()
            .zip(&normal)
            .filter(|(r, nm)| **r && !**nm)
            .count();
        results.push(ErrorPath {
            function: func.name.clone(),
            from,
            to,
            reaches_exit,
            error_only_blocks,
        });
    }
    results
}

/// Maximum number of source definitions reported per tainted use;
/// larger sets are truncated and flagged via [`TaintedUse::truncated`].
const MAX_TAINT_SOURCES: usize = 16;

/// Per-variable taint environment: variable name → set of source
/// [`DefId`]s that may flow into it. Invariant: only non-empty sets
/// are stored (a killed/clean variable is absent).
type TaintEnv = BTreeMap<String, BTreeSet<DefId>>;

/// One unmodeled definition that may flow to a tainted use.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TaintSource {
    /// CFG-local id of the source definition.
    pub def_id: usize,
    /// Variable the source definition binds.
    pub variable: String,
    /// Position of the source definition.
    pub pos: SourcePos,
}

/// A variable use that may depend on unmodeled definitions — the
/// documented-subset taint analysis (roadmap 2D/D6 item 3).
///
/// **Sources** are [`Definition`]s with `value: None`: right-hand
/// sides the frontend could not summarize (call results, parameter
/// bindings, destructuring, field/index reads). Each is treated as
/// an independent external input. **Propagation** follows the
/// frontend-summarized [`DefValue`] trees: `Const` kills taint,
/// `Var`/`Expr` defs inherit the union of their operand variables'
/// sources, and `None` defs start a fresh source. **Sinks** are
/// every recorded [`VariableUse`] and every [`Expr::Var`] leaf inside
/// [`ExprUse`]s.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TaintedUse {
    /// Function containing the use.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// Source definitions that may taint this use, ordered by
    /// position then id and bounded by [`MAX_TAINT_SOURCES`].
    pub sources: Vec<TaintSource>,
    /// Whether `sources` was truncated at the cap.
    pub truncated: bool,
    /// Callees of calls evaluated by the same statement whose
    /// argument or receiver expressions read this variable — the
    /// sink context (`exec(cmd)` reports `cmd` with `["exec"]`;
    /// roadmap 2D/D6 call-use recording). Empty when the use does
    /// not feed a recorded call. Matching is by variable name
    /// against [`CallRecord::args`]/[`CallRecord::receiver`], so a
    /// use inside a nested expression of an argument still
    /// attributes to that call's callee.
    #[serde(default)]
    pub call_context: Vec<String>,
}

/// Source set contributed by one definition, given the taint
/// environment at its program point.
fn taint_def_sources(def: &Definition, env: &TaintEnv) -> BTreeSet<DefId> {
    match &def.value {
        // Unmodeled RHS: the definition is itself a source.
        None => BTreeSet::from([def.id]),
        Some(DefValue::Const(_)) => BTreeSet::new(),
        // `x = x` marks an incoming-value binding (e.g. a function
        // parameter recorded for interprocedural seeding): the value
        // originates outside the modeled definitions, so it is a
        // source when the environment carries no prior taint for it.
        Some(DefValue::Var(v)) if v == &def.variable => env
            .get(v)
            .cloned()
            .unwrap_or_else(|| BTreeSet::from([def.id])),
        Some(DefValue::Var(v)) => env.get(v).cloned().unwrap_or_default(),
        Some(DefValue::Expr(e)) => {
            let mut vars = BTreeSet::new();
            expr_vars(e, &mut vars);
            vars.iter()
                .filter_map(|v| env.get(*v))
                .flatten()
                .copied()
                .collect()
        }
        // Variant constructors are modeled bindings like constants:
        // payload arguments are not tracked, so the binding itself is
        // not a taint source (payload taint is X12 remainder scope).
        Some(DefValue::Variant(_)) => BTreeSet::new(),
    }
}

/// Fold one statement's definitions into `env` (uses are observed
/// before defs, matching reaching-definitions ordering).
fn taint_apply_defs(env: &mut TaintEnv, stmt: &Statement) {
    for def in &stmt.defs {
        // Uninitialized declarations (`int x;`) bind a fresh,
        // value-less name: they kill prior taint without becoming a
        // source themselves — `uninitialized_uses` owns that finding.
        if def.uninitialized {
            env.remove(&def.variable);
            continue;
        }
        let sources = taint_def_sources(def, env);
        if sources.is_empty() {
            env.remove(&def.variable);
        } else {
            env.insert(def.variable.clone(), sources);
        }
    }
}

/// Block exit environment: `in` folded through the block's
/// statements.
fn taint_block_out(ins: &TaintEnv, block: &BasicBlock) -> TaintEnv {
    let mut env = ins.clone();
    for stmt in &block.statements {
        taint_apply_defs(&mut env, stmt);
    }
    env
}

/// Merge `other`'s per-variable source sets into `env` (union join).
fn taint_env_merge(env: &mut TaintEnv, other: &TaintEnv) {
    for (var, sources) in other {
        env.entry(var.clone())
            .or_default()
            .extend(sources.iter().copied());
    }
}

/// Run the documented-subset taint analysis over a function CFG.
///
/// Forward may-analysis: each block's input environment is the union
/// of its predecessors' outputs; a definition kills its variable's
/// previous sources and contributes the sources of the variables its
/// summarized value reads (or itself, when unsummarized). Iterates to
/// a fixpoint — source sets only grow and are bounded by the number
/// of definitions, so termination is guaranteed. Reports every use
/// whose variable may carry at least one source, with the bounded
/// source list.
pub fn taint_analysis(func: &FunctionGraph) -> Vec<TaintedUse> {
    // def_id -> Definition lookup for source reconstruction.
    let mut defs_by_id: HashMap<DefId, &Definition> = HashMap::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for def in &stmt.defs {
                defs_by_id.insert(def.id, def);
            }
        }
    }

    // predecessors
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    // in[b] / out[b]: per-variable source sets
    let mut ins: Vec<TaintEnv> = vec![TaintEnv::new(); func.blocks.len()];
    let mut outs: Vec<TaintEnv> = vec![TaintEnv::new(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let mut new_in = TaintEnv::new();
            for &p in &preds[block.id] {
                taint_env_merge(&mut new_in, &outs[p]);
            }
            let new_out = taint_block_out(&new_in, block);
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    // Result pass: walk statements in order, reporting uses whose
    // variable carries sources. `call_vars` collects, per recorded
    // call in the statement, the variable names its receiver and
    // argument expressions read — a tainted use feeding a call
    // argument is a sink candidate and gets the callee as
    // `call_context` (2D/D6 call-use recording).
    let mut results = Vec::new();
    let report_use = |env: &TaintEnv,
                      variable: &str,
                      use_pos: SourcePos,
                      call_context: Vec<String>,
                      results: &mut Vec<TaintedUse>| {
        let Some(source_ids) = env.get(variable) else {
            return;
        };
        if source_ids.is_empty() {
            return;
        }
        let mut sources: Vec<TaintSource> = source_ids
            .iter()
            .filter_map(|id| defs_by_id.get(id))
            .map(|d| TaintSource {
                def_id: d.id.0,
                variable: d.variable.clone(),
                pos: d.pos,
            })
            .collect();
        sources.sort_by_key(|s| (s.pos.row, s.pos.col, s.def_id));
        let truncated = sources.len() > MAX_TAINT_SOURCES;
        sources.truncate(MAX_TAINT_SOURCES);
        results.push(TaintedUse {
            function: func.name.clone(),
            variable: variable.to_string(),
            use_pos,
            sources,
            truncated,
            call_context,
        });
    };

    for block in &func.blocks {
        let mut env = ins[block.id].clone();
        for stmt in &block.statements {
            // Per-call variable sets read by receiver/argument
            // expressions, for sink attribution.
            let call_vars: Vec<(String, BTreeSet<&str>)> = stmt
                .calls
                .iter()
                .map(|c| {
                    let mut vars = BTreeSet::new();
                    if let Some(r) = &c.receiver {
                        expr_vars(r, &mut vars);
                    }
                    for arg in c.args.iter().flatten() {
                        expr_vars(arg, &mut vars);
                    }
                    (c.callee.clone(), vars)
                })
                .collect();
            let context_of = |variable: &str| -> Vec<String> {
                let mut ctx: Vec<String> = call_vars
                    .iter()
                    .filter(|(_, vars)| vars.contains(variable))
                    .map(|(callee, _)| callee.clone())
                    .collect();
                ctx.sort();
                ctx.dedup();
                ctx
            };
            // Frontends may record the same variable read both as a
            // `VariableUse` and as a leaf of an `ExprUse`; report each
            // (variable, position) once per statement.
            let mut seen: BTreeSet<(&str, SourcePos)> = BTreeSet::new();
            for u in &stmt.uses {
                if seen.insert((u.variable.as_str(), u.pos)) {
                    report_use(
                        &env,
                        &u.variable,
                        u.pos,
                        context_of(&u.variable),
                        &mut results,
                    );
                }
            }
            for eu in &stmt.expr_uses {
                let mut vars = BTreeSet::new();
                expr_vars(&eu.expr, &mut vars);
                for v in vars {
                    if seen.insert((v, eu.pos)) {
                        report_use(&env, v, eu.pos, context_of(v), &mut results);
                    }
                }
            }
            taint_apply_defs(&mut env, stmt);
        }
    }

    results
}

// ---------------------------------------------------------------------
// Null analysis (roadmap 2D/D6 item 4 first slice)
// ---------------------------------------------------------------------

/// A variable use whose value may be null-ish, reported by either
/// nullness analysis (roadmap 2D/D6 item 4 — null/optional-value
/// reasoning; capability X11 first slice).
///
/// [`null_analysis`] (`null-analysis`) reports the **definitely-null**
/// subset: a variable is reported only when every path reaching the
/// use binds it to a null-ish literal ([`ConstValue::Null`] or
/// [`ConstValue::Undefined`] — `None`/`null`/`undefined`/`nil`/`NULL`/
/// `nullptr` as recorded by the frontend lowerings). Nullness flows
/// through [`DefValue::Var`] copies (`y = x` inherits `x`'s state) and
/// is killed by every other definition shape — constants, summarized
/// expressions, and unmodeled right-hand sides (calls, parameters,
/// destructuring) are all treated as "not provably null". Joins
/// intersect: a variable null on only some paths is not reported.
///
/// [`maybe_null_analysis`] (`maybe-null-analysis`) reports the
/// complementary **maybe-null** subset: variables a null-ish literal
/// can reach on *some* but not all paths (union joins; unmodeled
/// right-hand sides kill rather than seed). Uses already covered by
/// the definite analysis are excluded, so the two partition the
/// finding space.
///
/// **Sinks** are every recorded [`VariableUse`] and every
/// [`Expr::Var`] leaf inside [`ExprUse`]s, mirroring taint analysis;
/// uses feeding a recorded call's arguments/receiver carry the callee
/// as [`NullUse::call_context`]. Unreachable blocks are not reported.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NullUse {
    /// Function containing the use.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// Callees of calls evaluated by the same statement whose
    /// argument or receiver expressions read this variable — the
    /// sink context, same convention as [`TaintedUse::call_context`].
    /// Empty when the use does not feed a recorded call.
    #[serde(default)]
    pub call_context: Vec<String>,
}

/// Transfer one definition against the definitely-null set `env`:
/// insert the variable when the definition provably binds null,
/// remove it otherwise. `env` only ever contains variables that are
/// null on every path to this point.
fn null_transfer_def(def: &Definition, env: &mut BTreeSet<String>) {
    let is_null = match &def.value {
        Some(DefValue::Const(c)) => c.is_nullish(),
        Some(DefValue::Var(v)) => env.contains(v),
        Some(DefValue::Expr(e)) => {
            matches!(e, Expr::Const(c) if c.is_nullish())
        }
        _ => false,
    };
    if is_null {
        env.insert(def.variable.clone());
    } else {
        env.remove(&def.variable);
    }
}

/// Fold one statement's definitions into `env`.
fn null_apply_defs(env: &mut BTreeSet<String>, stmt: &Statement) {
    for def in &stmt.defs {
        null_transfer_def(def, env);
    }
}

/// Per-block inputs and reachability for the nullness flow
/// analyses: `ins[b]` is the lattice value flowing into block `b`.
struct NullFlow {
    ins: Vec<BTreeSet<String>>,
    reachable: Vec<bool>,
}

/// Successor/predecessor lists and the set of blocks reachable from
/// the entry block (dead code is never reported).
fn null_cfg_shape(func: &FunctionGraph) -> (Vec<Vec<usize>>, Vec<bool>) {
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    let mut reachable = vec![false; func.blocks.len()];
    if func.entry < reachable.len() {
        let mut stack = vec![func.entry];
        reachable[func.entry] = true;
        while let Some(b) = stack.pop() {
            for &s in &func.blocks[b].successors {
                if s < reachable.len() && !reachable[s] {
                    reachable[s] = true;
                    stack.push(s);
                }
            }
        }
    }
    (preds, reachable)
}

/// Definitely-null environments: forward must-analysis over the set of
/// variables bound to null-ish literals on every incoming path.
/// `in[b]` is the *intersection* of predecessor `out` sets; the entry
/// block starts empty and unreachable blocks get the universe boundary
/// like other must-analyses in this module. Iterates to a fixpoint —
/// sets only shrink at joins, so termination is guaranteed.
fn null_must_envs(func: &FunctionGraph) -> NullFlow {
    // Universe: every variable mentioned anywhere (the must-boundary).
    let mut universe = BTreeSet::new();
    for block in &func.blocks {
        for stmt in &block.statements {
            for u in &stmt.uses {
                universe.insert(u.variable.clone());
            }
            for d in &stmt.defs {
                universe.insert(d.variable.clone());
            }
        }
    }

    let (preds, reachable) = null_cfg_shape(func);

    // Must-analyses iterate from the top (universe): intersection can
    // only shrink sets, so starting empty would under-approximate.
    let mut ins: Vec<BTreeSet<String>> = vec![universe.clone(); func.blocks.len()];
    let mut outs: Vec<BTreeSet<String>> = vec![universe.clone(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let new_in = if block.id == func.entry {
                BTreeSet::new()
            } else if preds[block.id].is_empty() {
                universe.clone()
            } else {
                let mut it = preds[block.id].iter();
                let mut inter = outs[*it.next().unwrap()].clone();
                for &p in it {
                    inter = inter.intersection(&outs[p]).cloned().collect();
                }
                inter
            };
            let mut new_out = new_in.clone();
            for stmt in &block.statements {
                null_apply_defs(&mut new_out, stmt);
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    NullFlow { ins, reachable }
}

/// Run the definitely-null analysis over a function CFG.
///
/// Reports uses whose variable is bound to a null-ish literal on
/// *every* path reaching it — see [`NullUse`] for the documented
/// subset. Unreachable blocks are not reported.
pub fn null_analysis(func: &FunctionGraph) -> Vec<NullUse> {
    let NullFlow { ins, reachable } = null_must_envs(func);

    // Result pass: report uses whose variable is definitely null,
    // mirroring taint's use/expr_use dedup and call-context attribution.
    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = ins[block.id].clone();
        for stmt in &block.statements {
            let call_vars: Vec<(String, BTreeSet<&str>)> = stmt
                .calls
                .iter()
                .map(|c| {
                    let mut vars = BTreeSet::new();
                    if let Some(r) = &c.receiver {
                        expr_vars(r, &mut vars);
                    }
                    for arg in c.args.iter().flatten() {
                        expr_vars(arg, &mut vars);
                    }
                    (c.callee.clone(), vars)
                })
                .collect();
            let context_of = |variable: &str| -> Vec<String> {
                let mut ctx: Vec<String> = call_vars
                    .iter()
                    .filter(|(_, vars)| vars.contains(variable))
                    .map(|(callee, _)| callee.clone())
                    .collect();
                ctx.sort();
                ctx.dedup();
                ctx
            };
            // Frontends may record the same variable read both as a
            // `VariableUse` and as a leaf of an `ExprUse`; report each
            // (variable, position) once per statement.
            let mut seen: BTreeSet<(&str, SourcePos)> = BTreeSet::new();
            for u in &stmt.uses {
                if seen.insert((u.variable.as_str(), u.pos)) && env.contains(&u.variable) {
                    results.push(NullUse {
                        function: func.name.clone(),
                        variable: u.variable.clone(),
                        use_pos: u.pos,
                        call_context: context_of(&u.variable),
                    });
                }
            }
            for eu in &stmt.expr_uses {
                let mut vars = BTreeSet::new();
                expr_vars(&eu.expr, &mut vars);
                for v in vars {
                    if seen.insert((v, eu.pos)) && env.contains(v) {
                        results.push(NullUse {
                            function: func.name.clone(),
                            variable: v.to_string(),
                            use_pos: eu.pos,
                            call_context: context_of(v),
                        });
                    }
                }
            }
            null_apply_defs(&mut env, stmt);
        }
    }

    results
}

/// Transfer one definition against the maybe-null set `env`:
/// insert the variable when the definition may bind a null-ish
/// literal, remove it when the definition provably binds something
/// else. Mirrors [`null_transfer_def`] but for the may-lattice.
fn maybe_null_transfer_def(def: &Definition, env: &mut BTreeSet<String>) {
    let nullish = match &def.value {
        Some(DefValue::Const(c)) => c.is_nullish(),
        Some(DefValue::Var(v)) => env.contains(v),
        Some(DefValue::Expr(e)) => matches!(e, Expr::Const(c) if c.is_nullish()),
        _ => false,
    };
    if nullish {
        env.insert(def.variable.clone());
    } else {
        env.remove(&def.variable);
    }
}

/// Fold one statement's definitions into the maybe-null `env`.
fn maybe_null_apply_defs(env: &mut BTreeSet<String>, stmt: &Statement) {
    for def in &stmt.defs {
        maybe_null_transfer_def(def, env);
    }
}

/// Maybe-null environments: forward may-analysis over the set of
/// variables that *may* be bound to a null-ish literal on some
/// incoming path. `in[b]` is the *union* of predecessor `out` sets;
/// the entry block and unreachable blocks start empty (the may-bottom).
/// Sets only grow at joins, so the fixpoint terminates.
fn maybe_null_envs(func: &FunctionGraph) -> NullFlow {
    let (preds, reachable) = null_cfg_shape(func);
    let mut ins: Vec<BTreeSet<String>> = vec![BTreeSet::new(); func.blocks.len()];
    let mut outs: Vec<BTreeSet<String>> = vec![BTreeSet::new(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let new_in = if block.id == func.entry || preds[block.id].is_empty() {
                BTreeSet::new()
            } else {
                let mut u = BTreeSet::new();
                for &p in &preds[block.id] {
                    u.extend(outs[p].iter().cloned());
                }
                u
            };
            let mut new_out = new_in.clone();
            for stmt in &block.statements {
                maybe_null_apply_defs(&mut new_out, stmt);
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    NullFlow { ins, reachable }
}

/// Run the maybe-null analysis over a function CFG (capability X11
/// first slice).
///
/// Reports uses whose variable may evaluate to a null-ish literal on
/// *some* path reaching it — the join cases [`null_analysis`]
/// deliberately discards (null bound on only one branch). A variable
/// stays maybe-null until a later definition provably binds a
/// non-nullish value; unmodeled right-hand sides (calls, parameters,
/// destructuring) kill maybe-nullness rather than seeding it, so call
/// results that *may* return null are not yet sources — that needs
/// interprocedural return summaries (X12 territory). Uses already
/// reported as definitely-null by [`null_analysis`] are excluded, so
/// the two analyses partition the finding space: `null-analysis`
/// reports must-null uses, `maybe-null-analysis` reports the remaining
/// may-null uses. Same use/expr_use dedup and call-context attribution
/// as [`null_analysis`]; unreachable blocks are not reported.
pub fn maybe_null_analysis(func: &FunctionGraph) -> Vec<NullUse> {
    let NullFlow {
        ins: may_ins,
        reachable,
    } = maybe_null_envs(func);
    // Definitely-null inputs, recomputed for the exclusion check —
    // cheap relative to lowering and keeps the two result sets
    // disjoint without threading both lattices through one pass.
    let NullFlow { ins: must_ins, .. } = null_must_envs(func);

    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut may_env = may_ins[block.id].clone();
        let mut must_env = must_ins[block.id].clone();
        for stmt in &block.statements {
            let call_vars: Vec<(String, BTreeSet<&str>)> = stmt
                .calls
                .iter()
                .map(|c| {
                    let mut vars = BTreeSet::new();
                    if let Some(r) = &c.receiver {
                        expr_vars(r, &mut vars);
                    }
                    for arg in c.args.iter().flatten() {
                        expr_vars(arg, &mut vars);
                    }
                    (c.callee.clone(), vars)
                })
                .collect();
            let context_of = |variable: &str| -> Vec<String> {
                let mut ctx: Vec<String> = call_vars
                    .iter()
                    .filter(|(_, vars)| vars.contains(variable))
                    .map(|(callee, _)| callee.clone())
                    .collect();
                ctx.sort();
                ctx.dedup();
                ctx
            };
            let mut seen: BTreeSet<(String, SourcePos)> = BTreeSet::new();
            let mut report = |variable: &str, pos: SourcePos| {
                if seen.insert((variable.to_string(), pos))
                    && may_env.contains(variable)
                    && !must_env.contains(variable)
                {
                    results.push(NullUse {
                        function: func.name.clone(),
                        variable: variable.to_string(),
                        use_pos: pos,
                        call_context: context_of(variable),
                    });
                }
            };
            for u in &stmt.uses {
                report(&u.variable, u.pos);
            }
            for eu in &stmt.expr_uses {
                let mut vars = BTreeSet::new();
                expr_vars(&eu.expr, &mut vars);
                for v in vars {
                    report(v, eu.pos);
                }
            }
            maybe_null_apply_defs(&mut may_env, stmt);
            null_apply_defs(&mut must_env, stmt);
        }
    }

    results
}

// ---------------------------------------------------------------------
// Option-variant state analysis (capability X12 first slice —
// `docs/decisions/option-state-analysis.md`)
// ---------------------------------------------------------------------

/// A variable use whose value may be `Option::None`, reported by the
/// option-state analyses. Mirrors [`NullUse`]: same fields, same sink
/// convention (`call_context` attributes uses feeding recorded call
/// arguments/receivers, so `.unwrap()`/`.expect()` sinks surface for
/// free).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NoneUse {
    /// Function containing the use.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// Callees of calls evaluated by the same statement whose
    /// argument or receiver expressions read this variable.
    #[serde(default)]
    pub call_context: Vec<String>,
}

/// A variable use whose value may be `Result::Err`, reported by the
/// result-state analyses. Mirrors [`NoneUse`]: same fields, same sink
/// convention (`call_context` attributes uses feeding recorded call
/// arguments/receivers, so `.unwrap()`/`?`-adjacent sinks surface for
/// free).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ErrUse {
    /// Function containing the use.
    pub function: String,
    /// Variable being used.
    pub variable: String,
    /// Position of the use.
    pub use_pos: SourcePos,
    /// Callees of calls evaluated by the same statement whose
    /// argument or receiver expressions read this variable.
    #[serde(default)]
    pub call_context: Vec<String>,
}

/// Whether a recorded variant value is `Option::None` — the enum path
/// is stored as spelled, so the last `::` segment must be `Option`.
fn is_option_none(v: &VariantValue) -> bool {
    v.variant == "None" && v.enum_.rsplit("::").next() == Some("Option")
}

/// Whether a recorded variant value is `Result::Err` — same spelled
/// path convention as [`is_option_none`].
fn is_result_err(v: &VariantValue) -> bool {
    v.variant == "Err" && v.enum_.rsplit("::").next() == Some("Result")
}

/// Whether a recorded variant value is `Option::Some` — the "safe"
/// complement of [`is_option_none`] used by panic-edge suppression.
fn is_option_some(v: &VariantValue) -> bool {
    v.variant == "Some" && v.enum_.rsplit("::").next() == Some("Option")
}

/// Whether a recorded variant value is `Result::Ok` — the "safe"
/// complement of [`is_result_err`].
fn is_result_ok(v: &VariantValue) -> bool {
    v.variant == "Ok" && v.enum_.rsplit("::").next() == Some("Result")
}

/// Whether a definition binds the predicate-selected variant in the
/// current variant environment: `Variant` constructors match directly,
/// `Var` copies inherit the source variable's membership,
/// `Expr::Variant` leaves match at the top level, and every other
/// shape (other variants, unmodeled RHS) does not.
fn variant_transfer_def(
    def: &Definition,
    env: &BTreeSet<String>,
    is_target: &dyn Fn(&VariantValue) -> bool,
) -> bool {
    match &def.value {
        Some(DefValue::Variant(v)) => is_target(v),
        Some(DefValue::Var(v)) => env.contains(v),
        Some(DefValue::Expr(e)) => matches!(e, Expr::Variant(v) if is_target(v)),
        _ => false,
    }
}

/// Fold one statement's definitions into the variant `env`: insert
/// variables bound to the predicate-selected variant, remove the rest.
fn variant_apply_defs(
    env: &mut BTreeSet<String>,
    stmt: &Statement,
    is_target: &dyn Fn(&VariantValue) -> bool,
) {
    for def in &stmt.defs {
        let is_target_def = variant_transfer_def(def, env, is_target);
        if is_target_def {
            env.insert(def.variable.clone());
        } else {
            env.remove(&def.variable);
        }
    }
}

/// Whether `variable` belongs to the predicate-selected variant set
/// at a point inside `block`, given the block-entry environment
/// `entry`: folds every definition that textually precedes `pos`
/// (same-block straight-line order) through the variant transfer.
/// Used by panic-edge suppression so `let x = Some(..); x.unwrap()`
/// in one block proves safe while an earlier `x = None` disproves it.
fn env_contains_at(
    entry: &BTreeSet<String>,
    block: &BasicBlock,
    variable: &str,
    pos: SourcePos,
    is_target: &dyn Fn(&VariantValue) -> bool,
) -> bool {
    let mut env = entry.clone();
    for stmt in &block.statements {
        for def in &stmt.defs {
            if def.pos < pos {
                if variant_transfer_def(def, &env, is_target) {
                    env.insert(def.variable.clone());
                } else {
                    env.remove(&def.variable);
                }
            }
        }
    }
    env.contains(variable)
}

/// Apply one [`VariantRefinement`] to `env` like an entry
/// definition: a refinement pinning the target variant inserts the
/// variable; any other variant removes it (the variable is provably
/// *not* the target on every path into the refined block).
fn variant_apply_refinement(
    env: &mut BTreeSet<String>,
    r: &VariantRefinement,
    is_target: &dyn Fn(&VariantValue) -> bool,
) {
    if is_target(&r.variant) {
        env.insert(r.variable.clone());
    } else {
        env.remove(&r.variable);
    }
}

/// Variant-state environments for the variant analyses.
/// `must` selects the lattice: must-analysis intersects predecessor
/// outputs (universe boundary, shrinking sets) while may-analysis
/// unions them (empty boundary, growing sets). The per-definition
/// transfer is identical for both — the same predicate that proves
/// the variant in the must-lattice seeds the may-lattice.
/// [`FunctionGraph::variant_refinements`] apply at refined block
/// entries after the join, before statement transfer.
fn variant_envs(
    func: &FunctionGraph,
    must: bool,
    is_target: &dyn Fn(&VariantValue) -> bool,
) -> NullFlow {
    // Universe: every variable mentioned anywhere (the must-boundary;
    // unused by the may-lattice).
    let mut universe = BTreeSet::new();
    if must {
        for block in &func.blocks {
            for stmt in &block.statements {
                for u in &stmt.uses {
                    universe.insert(u.variable.clone());
                }
                for d in &stmt.defs {
                    universe.insert(d.variable.clone());
                }
            }
        }
    }

    let (preds, reachable) = null_cfg_shape(func);

    // Pattern refinements grouped by entry block (X12 narrowing).
    let mut refinements: HashMap<usize, Vec<&VariantRefinement>> = HashMap::new();
    for r in &func.variant_refinements {
        refinements.entry(r.block).or_default().push(r);
    }

    // Must starts from the top (universe): intersection can only
    // shrink sets. May starts from the bottom (empty): union can only
    // grow them. `boundary` is also the in-value for unreachable
    // blocks with no predecessors.
    let boundary = if must { universe } else { BTreeSet::new() };
    let mut ins: Vec<BTreeSet<String>> = vec![boundary.clone(); func.blocks.len()];
    let mut outs: Vec<BTreeSet<String>> = vec![boundary.clone(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            let mut new_in = if block.id == func.entry {
                BTreeSet::new()
            } else if preds[block.id].is_empty() {
                boundary.clone()
            } else if must {
                let mut it = preds[block.id].iter();
                let mut inter = outs[*it.next().unwrap()].clone();
                for &p in it {
                    inter = inter.intersection(&outs[p]).cloned().collect();
                }
                inter
            } else {
                let mut u = BTreeSet::new();
                for &p in &preds[block.id] {
                    u.extend(outs[p].iter().cloned());
                }
                u
            };
            if let Some(rs) = refinements.get(&block.id) {
                for r in rs {
                    variant_apply_refinement(&mut new_in, r, is_target);
                }
            }
            let mut new_out = new_in.clone();
            for stmt in &block.statements {
                variant_apply_defs(&mut new_out, stmt, is_target);
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
            }
        }
    }

    NullFlow { ins, reachable }
}

/// Result pass shared by the variant-state analyses: walk each
/// reachable block's statements with the running env, report uses
/// whose variable satisfies `is_target`, then apply defs. `must_ins`
/// is `Some` for the may-analysis (excludes definitely-target uses)
/// and `None` for the must-analysis. `make_use` builds the per-use
/// result record so each analysis keeps its own fact type.
fn variant_report_pass<T>(
    func: &FunctionGraph,
    may_ins: &[BTreeSet<String>],
    reachable: &[bool],
    must_ins: Option<&[BTreeSet<String>]>,
    is_target: &dyn Fn(&VariantValue) -> bool,
    make_use: impl Fn(String, String, SourcePos, Vec<String>) -> T,
) -> Vec<T> {
    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = may_ins[block.id].clone();
        let mut must_env = must_ins.map(|m| m[block.id].clone());
        for stmt in &block.statements {
            let call_vars: Vec<(String, BTreeSet<&str>)> = stmt
                .calls
                .iter()
                .map(|c| {
                    let mut vars = BTreeSet::new();
                    if let Some(r) = &c.receiver {
                        expr_vars(r, &mut vars);
                    }
                    for arg in c.args.iter().flatten() {
                        expr_vars(arg, &mut vars);
                    }
                    (c.callee.clone(), vars)
                })
                .collect();
            let context_of = |variable: &str| -> Vec<String> {
                let mut ctx: Vec<String> = call_vars
                    .iter()
                    .filter(|(_, vars)| vars.contains(variable))
                    .map(|(callee, _)| callee.clone())
                    .collect();
                ctx.sort();
                ctx.dedup();
                ctx
            };
            let mut seen: BTreeSet<(String, SourcePos)> = BTreeSet::new();
            let mut report = |variable: &str, pos: SourcePos| {
                let excluded = must_env.as_ref().is_some_and(|m| m.contains(variable));
                if seen.insert((variable.to_string(), pos)) && env.contains(variable) && !excluded {
                    results.push(make_use(
                        func.name.clone(),
                        variable.to_string(),
                        pos,
                        context_of(variable),
                    ));
                }
            };
            for u in &stmt.uses {
                report(&u.variable, u.pos);
            }
            for eu in &stmt.expr_uses {
                let mut vars = BTreeSet::new();
                expr_vars(&eu.expr, &mut vars);
                for v in vars {
                    report(v, eu.pos);
                }
            }
            variant_apply_defs(&mut env, stmt, is_target);
            if let Some(m) = &mut must_env {
                variant_apply_defs(m, stmt, is_target);
            }
        }
    }
    results
}

/// Run the definitely-`None` analysis over a function CFG
/// (capability X12 first slice).
///
/// Reports uses whose variable is bound to `Option::None` on *every*
/// path reaching it — `None`/`Option::None` literals recorded by the
/// Rust lowering as [`DefValue::Variant`]. `Var` copies inherit;
/// `Option::Some`, other variant constructors, and unmodeled
/// right-hand sides (calls, parameters) kill the state, so call
/// results that may return `None` are not yet sources (interprocedural
/// summaries are X12 remainder work). Unreachable blocks are not
/// reported.
pub fn option_none_analysis(func: &FunctionGraph) -> Vec<NoneUse> {
    let NullFlow { ins, reachable } = variant_envs(func, true, &is_option_none);
    variant_report_pass(
        func,
        &ins,
        &reachable,
        None,
        &is_option_none,
        |function, variable, use_pos, call_context| NoneUse {
            function,
            variable,
            use_pos,
            call_context,
        },
    )
}

/// Run the maybe-`None` analysis over a function CFG — the join
/// cases [`option_none_analysis`] discards (`None` bound on only some
/// paths). Uses already reported as definitely-`None` are excluded,
/// so the two analyses partition the finding space. Same sinks,
/// dedup, and call-context attribution as [`option_none_analysis`];
/// unreachable blocks are not reported.
pub fn maybe_option_none_analysis(func: &FunctionGraph) -> Vec<NoneUse> {
    let NullFlow {
        ins: may_ins,
        reachable,
    } = variant_envs(func, false, &is_option_none);
    let NullFlow { ins: must_ins, .. } = variant_envs(func, true, &is_option_none);
    variant_report_pass(
        func,
        &may_ins,
        &reachable,
        Some(&must_ins),
        &is_option_none,
        |function, variable, use_pos, call_context| NoneUse {
            function,
            variable,
            use_pos,
            call_context,
        },
    )
}

/// Run the definitely-`Err` analysis over a function CFG (capability
/// X12 `Result` slice — mirrors [`option_none_analysis`]).
///
/// Reports uses whose variable is bound to `Result::Err` on *every*
/// path reaching it — `Err(_)`/`Result::Err(_)` constructors recorded
/// by the Rust lowering as [`DefValue::Variant`]. `Var` copies
/// inherit; `Result::Ok`, other variant constructors, and unmodeled
/// right-hand sides kill the state, so call results that may return
/// `Err` are not yet sources (interprocedural summaries are X12
/// remainder work). Unreachable blocks are not reported.
pub fn result_err_analysis(func: &FunctionGraph) -> Vec<ErrUse> {
    let NullFlow { ins, reachable } = variant_envs(func, true, &is_result_err);
    variant_report_pass(
        func,
        &ins,
        &reachable,
        None,
        &is_result_err,
        |function, variable, use_pos, call_context| ErrUse {
            function,
            variable,
            use_pos,
            call_context,
        },
    )
}

/// Run the maybe-`Err` analysis over a function CFG — the join cases
/// [`result_err_analysis`] discards (`Err` bound on only some paths).
/// Uses already reported as definitely-`Err` are excluded, so the two
/// analyses partition the finding space. Same sinks, dedup, and
/// call-context attribution as [`result_err_analysis`]; unreachable
/// blocks are not reported.
pub fn maybe_result_err_analysis(func: &FunctionGraph) -> Vec<ErrUse> {
    let NullFlow {
        ins: may_ins,
        reachable,
    } = variant_envs(func, false, &is_result_err);
    let NullFlow { ins: must_ins, .. } = variant_envs(func, true, &is_result_err);
    variant_report_pass(
        func,
        &may_ins,
        &reachable,
        Some(&must_ins),
        &is_result_err,
        |function, variable, use_pos, call_context| ErrUse {
            function,
            variable,
            use_pos,
            call_context,
        },
    )
}

// ---------------------------------------------------------------------
// Interprocedural constant summaries (roadmap 2D/D4 first slice)
// ---------------------------------------------------------------------

/// One lattice cell of an interprocedural constant summary: what a
/// parameter or return position provably is across the analyzed
/// scope.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum SummaryCell {
    /// No evidence in the analyzed scope (no resolved call sites
    /// constrain the parameter; no return records for the function).
    Unknown,
    /// Every observed contribution agrees on this constant.
    Const(ConstValue),
    /// Contributions disagree or cannot be summarized — the position
    /// is not provably constant.
    Overdefined,
    /// The position provably yields no value (void/unit returns;
    /// never produced for parameters).
    Unit,
}

impl SummaryCell {
    /// Stable lowercase tag used in text/JSON reporting.
    pub fn label(&self) -> String {
        match self {
            SummaryCell::Unknown => "unknown".to_string(),
            SummaryCell::Const(c) => format!("const {c}"),
            SummaryCell::Overdefined => "overdefined".to_string(),
            SummaryCell::Unit => "unit".to_string(),
        }
    }
}

/// Parameter name plus its summary cell.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SummaryParam {
    /// Parameter name as recorded by the frontend.
    pub name: String,
    /// Joined constant cell across resolved call sites.
    pub cell: SummaryCell,
}

/// Context-insensitive parameter/return constant summary for one
/// function (roadmap 2D/D4). Named `InterproceduralSummary` to stay
/// distinct from [`crate::summaries::FunctionSummary`], the
/// syntax-directed per-function digest.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct InterproceduralSummary {
    /// Function label: the frontend-recorded entity qualifier
    /// (`Type::method`) or bare name.
    pub function: String,
    /// Canonical entity id (`function:{file}::{entity}`) when the
    /// frontend stamped `FunctionGraph::function_id` — the stable
    /// identity call-graph endpoints and `entities` facts share.
    /// `None` for graphs without a call-graph entity. The CLI
    /// relativizes the file portion against the analysis base
    /// (`strata analyze` root / current directory) before emitting
    /// or storing, matching `call_edge` endpoint convention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    /// Per-parameter cells aligned with `FunctionGraph::params`.
    pub params: Vec<SummaryParam>,
    /// Joined return-value cell across all recorded exits.
    pub returns: SummaryCell,
    /// Resolved call sites observed in the analyzed scope.
    pub call_sites: usize,
}

/// Result of [`interprocedural_summaries`]: per-function summaries
/// plus scope-level resolution statistics.
#[derive(Debug, Clone, Default)]
pub struct InterproceduralSummarySet {
    /// One summary per eligible function graph, in input order.
    pub summaries: Vec<InterproceduralSummary>,
    /// Input-graph index each summary describes, aligned with
    /// `summaries` — lets consumers (e.g. the interprocedural
    /// constant-propagation mode) join summaries back to graphs.
    pub graph_indices: Vec<usize>,
    /// Call records in scope whose callee resolved to no analyzed
    /// function (external callees, dynamic dispatch, unmodeled
    /// syntax).
    pub unresolved_calls: usize,
    /// Call records whose callee leaf matched more than one analyzed
    /// function — contributions went to none.
    pub ambiguous_calls: usize,
    /// Stated assumptions the summaries rely on.
    pub assumptions: Vec<String>,
}

/// Entity-ish label for resolution and reporting: the recorded
/// `qualifier` (`Type::method`) or the bare `name`.
fn summary_label(graph: &FunctionGraph) -> String {
    graph
        .qualifier
        .clone()
        .unwrap_or_else(|| graph.name.clone())
}

/// Whether a graph carries interprocedural evidence worth summarizing
/// (parameters, call records, or return records). Frontends that do
/// not populate these fields contribute nothing.
fn has_summary_evidence(graph: &FunctionGraph) -> bool {
    !graph.params.is_empty()
        || graph.blocks.iter().any(|b| {
            b.statements
                .iter()
                .any(|s| !s.calls.is_empty() || !s.returns.is_empty())
        })
}

/// Leaf name of a callee text for fallback resolution: the segment
/// after the last `::` or `.` (`a::b::c` → `c`, `recv.f` → `f`).
fn callee_leaf(callee: &str) -> &str {
    callee
        .rsplit("::")
        .next()
        .unwrap_or(callee)
        .rsplit('.')
        .next()
        .unwrap_or(callee)
}

/// Evaluate a call argument expression as a constant contribution.
/// Only syntactically constant expressions contribute `Const`;
/// variable references and unsummarizable arguments contribute
/// `Overdefined` (the parameter is not provably constant).
fn arg_contribution(expr: Option<&Expr>) -> SummaryCell {
    match expr {
        Some(e) => match e.eval(&HashMap::new()) {
            Some(c) => SummaryCell::Const(c),
            None => SummaryCell::Overdefined,
        },
        None => SummaryCell::Overdefined,
    }
}

/// Join one contribution into an accumulating parameter cell state.
#[derive(Clone, Default)]
struct ParamJoin {
    saw_any: bool,
    agreed: Option<ConstValue>,
    poisoned: bool,
}

impl ParamJoin {
    fn add(&mut self, cell: &SummaryCell) {
        self.saw_any = true;
        match cell {
            SummaryCell::Const(c) => match &self.agreed {
                None => self.agreed = Some(c.clone()),
                Some(a) if *a == *c => {}
                Some(_) => self.poisoned = true,
            },
            _ => self.poisoned = true,
        }
    }

    fn finish(&self) -> SummaryCell {
        if !self.saw_any {
            SummaryCell::Unknown
        } else if self.poisoned {
            SummaryCell::Overdefined
        } else {
            self.agreed
                .clone()
                .map(SummaryCell::Const)
                .unwrap_or(SummaryCell::Unknown)
        }
    }
}

/// Evaluate every recorded return against the seeded constant
/// environment and join the exits into one cell.
fn return_summary(func: &FunctionGraph, seed: &HashMap<String, ConstLat>) -> SummaryCell {
    let ConstEnvs { ins, reachable, .. } = const_envs_seeded(func, Some(seed), None);
    let mut saw_any = false;
    let mut saw_unit = false;
    let mut agreed: Option<ConstValue> = None;
    let mut poisoned = false;
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = ins[block.id].clone();
        for stmt in &block.statements {
            for rv in &stmt.returns {
                saw_any = true;
                if rv.unit {
                    saw_unit = true;
                    continue;
                }
                match &rv.expr {
                    // A value exit whose operand could not be
                    // summarized is not a unit exit.
                    None => poisoned = true,
                    Some(e) => match e.eval(&env) {
                        Some(c) => match &agreed {
                            None => agreed = Some(c),
                            Some(a) if *a == c => {}
                            Some(_) => poisoned = true,
                        },
                        None => poisoned = true,
                    },
                }
            }
            for def in &stmt.defs {
                env.insert(def.variable.clone(), const_transfer(def, &env));
            }
        }
    }
    if !saw_any {
        SummaryCell::Unknown
    } else if poisoned || (saw_unit && agreed.is_some()) {
        SummaryCell::Overdefined
    } else if let Some(c) = agreed {
        SummaryCell::Const(c)
    } else {
        // Every recorded exit produced no value.
        SummaryCell::Unit
    }
}

/// Resolution scope for interprocedural summaries over a graph
/// slice — shared by [`interprocedural_summaries`] and
/// [`constant_propagation_interprocedural`].
struct SummaryScope {
    /// Input-graph indices eligible for summaries, in input order.
    eligible: Vec<usize>,
    /// Entity-ish label (`Type::method`) → graph indices.
    full: HashMap<String, Vec<usize>>,
    /// Bare function name → graph indices (path/receiver fallback).
    leaf: HashMap<String, Vec<usize>>,
}

/// Build the [`SummaryScope`] for a graph slice.
fn summary_scope<G>(graphs: &[G]) -> SummaryScope
where
    G: std::borrow::Borrow<FunctionGraph>,
{
    let eligible: Vec<usize> = graphs
        .iter()
        .enumerate()
        .filter(|(_, g)| {
            let g = g.borrow();
            has_summary_evidence(g) && !g.name.is_empty() && !g.deferred
        })
        .map(|(i, _)| i)
        .collect();
    let mut full: HashMap<String, Vec<usize>> = HashMap::new();
    let mut leaf: HashMap<String, Vec<usize>> = HashMap::new();
    for &i in &eligible {
        let g = graphs[i].borrow();
        full.entry(summary_label(g)).or_default().push(i);
        leaf.entry(g.name.clone()).or_default().push(i);
    }
    SummaryScope {
        eligible,
        full,
        leaf,
    }
}

/// Resolve a recorded callee against the summary tables: exact
/// entity-label match first (`Type::method()`, qualified paths),
/// then the unique-leaf fallback (`recv.f()`, `f()`). Multiple
/// candidates at either level are ambiguous — the call contributes
/// to no function rather than guessing.
fn resolve_summary_target(
    full: &HashMap<String, Vec<usize>>,
    leaf: &HashMap<String, Vec<usize>>,
    callee: &str,
) -> Result<usize, &'static str> {
    let c = callee.trim();
    if let Some(v) = full.get(c) {
        return if v.len() == 1 {
            Ok(v[0])
        } else {
            Err("ambiguous")
        };
    }
    match leaf.get(callee_leaf(c)) {
        Some(v) if v.len() == 1 => Ok(v[0]),
        Some(_) => Err("ambiguous"),
        None => Err("unresolved"),
    }
}

/// Compute context-insensitive parameter/return constant summaries
/// over a set of function graphs (roadmap 2D/D4 first slice).
///
/// Scope: the graphs passed in — `strata dataflow` supplies one file's
/// graphs, so resolution and call-site evidence are file-local;
/// cross-file calls count as unresolved. Summaries are
/// context-insensitive and variant-agnostic: call sites under
/// different per-function `#[cfg]` variants contribute together.
///
/// Parameter cells require *every* resolved call site's corresponding
/// argument to evaluate to the same constant — variable arguments,
/// unsummarizable arguments, and missing arguments all poison the
/// cell to `Overdefined`. Return cells evaluate recorded return
/// operands under an environment seeded with the parameter cells, so
/// `fn f(x) { x + 1 }` summarizes its return only when `x` is a
/// proven constant.
/// Generic over the graph container so callers holding
/// `(FunctionGraph, Variant)` pairs can pass `&[&FunctionGraph]`
/// without cloning every graph (AUDIT-DF-002).
pub fn interprocedural_summaries<G>(graphs: &[G]) -> InterproceduralSummarySet
where
    G: std::borrow::Borrow<FunctionGraph>,
{
    let SummaryScope {
        eligible,
        full,
        leaf,
    } = summary_scope(graphs);

    // param contributions[target graph] -> per-param join state
    let mut joins: HashMap<usize, Vec<ParamJoin>> = HashMap::new();
    let mut call_sites: HashMap<usize, usize> = HashMap::new();
    let mut unresolved_calls = 0usize;
    let mut ambiguous_calls = 0usize;

    for &gi in &eligible {
        for block in &graphs[gi].borrow().blocks {
            for stmt in &block.statements {
                for rec in &stmt.calls {
                    let target = match resolve_summary_target(&full, &leaf, &rec.callee) {
                        Ok(t) => t,
                        Err("ambiguous") => {
                            ambiguous_calls += 1;
                            continue;
                        }
                        Err(_) => {
                            unresolved_calls += 1;
                            continue;
                        }
                    };
                    *call_sites.entry(target).or_insert(0) += 1;
                    let g = graphs[target].borrow();
                    // Effective argument list: a receiver call on a
                    // receiver-first method maps the receiver onto
                    // the first parameter; every other form aligns
                    // positionally.
                    let mut effective: Vec<Option<&Expr>> = Vec::with_capacity(g.params.len());
                    if rec.method
                        && (g.receiver_param
                            || g.params.first().map(String::as_str) == Some("self"))
                    {
                        effective.push(rec.receiver.as_ref());
                    }
                    effective.extend(rec.args.iter().map(|a| a.as_ref()));
                    let entry = joins
                        .entry(target)
                        .or_insert_with(|| vec![ParamJoin::default(); g.params.len()]);
                    for (i, join) in entry.iter_mut().enumerate() {
                        join.add(&arg_contribution(effective.get(i).copied().flatten()));
                    }
                }
            }
        }
    }

    let mut summaries = Vec::with_capacity(eligible.len());
    for &i in &eligible {
        let g = graphs[i].borrow();
        // Seed the constant environment with proven-constant
        // parameters only; unknown/overdefined parameters stay absent
        // (top), which the `x = x` parameter definitions fold to
        // `Overdefined`.
        let mut seed: HashMap<String, ConstLat> = HashMap::new();
        let joins_for = joins.get(&i);
        let mut params = Vec::with_capacity(g.params.len());
        for (pi, name) in g.params.iter().enumerate() {
            let cell = joins_for
                .and_then(|j| j.get(pi))
                .map(ParamJoin::finish)
                .unwrap_or(SummaryCell::Unknown);
            if let SummaryCell::Const(c) = &cell {
                seed.insert(name.clone(), ConstLat::Const(c.clone()));
            }
            params.push(SummaryParam {
                name: name.clone(),
                cell,
            });
        }
        summaries.push(InterproceduralSummary {
            function: summary_label(g),
            entity: g.function_id.clone(),
            params,
            returns: return_summary(g, &seed),
            call_sites: call_sites.get(&i).copied().unwrap_or(0),
        });
    }

    InterproceduralSummarySet {
        summaries,
        graph_indices: eligible,
        unresolved_calls,
        ambiguous_calls,
        assumptions: vec![
            "context-insensitive: call-site evidence is joined across the analyzed scope".to_string(),
            "scope is the provided function set (one file for `strata dataflow`); calls to functions outside it count as unresolved".to_string(),
            "parameter cells require every resolved argument to evaluate to the same constant; variable or unsummarizable arguments poison the cell".to_string(),
            "return cells evaluate recorded return operands under parameter-constant seeds only; local constants propagate, calls and unmodeled expressions do not".to_string(),
            "per-function cfg variants are merged; summaries are variant-agnostic within the analyzed scope".to_string(),
        ],
    }
}

/// Constant propagation with interprocedural call-result seeding —
/// the consumer half of the 2D/D4 first slice
/// (`docs/decisions/analysis-orchestration.md` §3), selected by the
/// `deep`/`corpus` analysis profiles.
///
/// Computes [`interprocedural_summaries`] over `graphs`, then seeds
/// each function's constant environment at definitions flagged
/// [`Definition::rhs_is_call`] — the frontend-attested `x = f()`
/// shape — when the statement pairs *exactly one* recorded call with
/// *exactly one* such definition whose variable the statement does
/// not read. The seed is the resolved callee summary's `returns`
/// cell, and only `SummaryCell::Const` seeds: unknown, overdefined,
/// and unit returns leave the definition `Overdefined`, matching
/// unresolved-call semantics.
///
/// Calls inside larger expressions are deliberately not attributed:
/// `rhs_is_call` is set only when the right-hand side is exactly one
/// call (parentheses unwrapped), so `x = x + f()`, `x = -f()`,
/// `x = f() as T`, `x = f()?`, multi-call statements,
/// destructuring, and defs whose variable is read by the statement
/// all stay `Overdefined`.
///
/// Seeds key on `(block, statement, def)` position rather than
/// [`DefId`] because lowerings clone `Definition`s into multiple
/// branch leaves (`let x = if c { f() } else { h() }`) — per-position
/// seeds keep each path's constant separate so the join meets them
/// correctly.
///
/// Returns one fact list per input graph, aligned by index (empty
/// for graphs with no constant uses), so callers keep per-graph
/// variant/provenance tagging. Generic over the graph container like
/// [`interprocedural_summaries`].
pub fn constant_propagation_interprocedural<G>(graphs: &[G]) -> Vec<Vec<ConstantFact>>
where
    G: std::borrow::Borrow<FunctionGraph>,
{
    let set = interprocedural_summaries(graphs);
    let scope = summary_scope(graphs);

    // Proven-constant return cells by input graph index. Only
    // `Const` returns seed — every other cell keeps the definition
    // `Overdefined`.
    let mut returns: HashMap<usize, ConstValue> = HashMap::new();
    for (s, &gi) in set.summaries.iter().zip(set.graph_indices.iter()) {
        if let SummaryCell::Const(c) = &s.returns {
            returns.insert(gi, c.clone());
        }
    }

    graphs
        .iter()
        .map(|g| {
            let g = g.borrow();
            let mut def_seeds: HashMap<(usize, usize, usize), ConstLat> = HashMap::new();
            if !returns.is_empty() {
                for block in &g.blocks {
                    for (si, stmt) in block.statements.iter().enumerate() {
                        if stmt.calls.len() != 1 || stmt.defs.len() != 1 {
                            continue;
                        }
                        let def = &stmt.defs[0];
                        if def.value.is_some()
                            || !def.rhs_is_call
                            || stmt.uses.iter().any(|u| u.variable == def.variable)
                        {
                            continue;
                        }
                        let Ok(target) =
                            resolve_summary_target(&scope.full, &scope.leaf, &stmt.calls[0].callee)
                        else {
                            continue;
                        };
                        if let Some(c) = returns.get(&target) {
                            def_seeds.insert((block.id, si, 0), ConstLat::Const(c.clone()));
                        }
                    }
                }
            }
            if def_seeds.is_empty() {
                constant_propagation(g)
            } else {
                const_facts(g, Some(&def_seeds))
            }
        })
        .collect()
}

// ---------------------------------------------------------------------
// Effect summaries (roadmap 2D/D6 item 5 first slice)
// ---------------------------------------------------------------------

/// Effect categories reported by [`effect_analysis`]
/// (roadmap 2D/D6 item 5 — resource/effect summaries).
///
/// The first slice classifies recorded [`CallRecord`]s against a
/// per-language name vocabulary for three effect families:
///
/// - [`EffectKind::Io`] — external input/output: console and standard
///   streams, file and directory operations, network/process/env
///   access, logging, and database/command-execution entry points.
/// - [`EffectKind::Allocation`] — heap/resource allocation through
///   recognized allocator entry points (`malloc` family, Rust
///   `Box::new`/`Rc::new`/`Arc::new`/`with_capacity`, Go `make`/`new`,
///   JS `ArrayBuffer`/`Buffer`, C++ `make_shared`/`make_unique`).
/// - [`EffectKind::Lock`] — lock/synchronization acquisition, release,
///   and blocking waits through recognized synchronization entry
///   points (mutexes, semaphores, conditions, barriers, `sleep`-family
///   delays, and unambiguous thread joins).
///
/// State-mutation effects (field/element stores, collection updates)
/// are deliberately not classified: nearly every definition is a
/// state change, and meaningful classification needs the LT2
/// resource/effect model rather than a name table.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EffectKind {
    /// External I/O — console/standard streams, file, directory,
    /// network, process, environment, logging, and database or
    /// command-execution entry points.
    Io,
    /// Heap/resource allocation via recognized allocator entry points.
    Allocation,
    /// Lock/synchronization acquisition, release, or blocking wait.
    Lock,
}

impl EffectKind {
    /// Stable lowercase tag used in text/JSON reporting.
    pub fn label(&self) -> &'static str {
        match self {
            EffectKind::Io => "io",
            EffectKind::Allocation => "allocation",
            EffectKind::Lock => "lock",
        }
    }
}

/// One call site whose callee matched the effect vocabulary.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct EffectSite {
    /// Callee as written at the call site.
    pub callee: String,
    /// Vocabulary-classified effect kinds, sorted.
    pub kinds: Vec<EffectKind>,
    /// Source position of the call expression.
    pub pos: SourcePos,
}

/// Context-insensitive effect summary for one function
/// (roadmap 2D/D6 item 5 first slice): the union of
/// vocabulary-classified effects at the function's own call sites and
/// effects propagated from resolved same-scope callees.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FunctionEffects {
    /// Function label: the frontend-recorded entity qualifier
    /// (`Type::method`) or bare name.
    pub function: String,
    /// Canonical entity id (`function:{file}::{entity}`) when the
    /// frontend stamped `FunctionGraph::function_id`; `None` for
    /// deferred contexts and unnamed graphs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    /// `true` for deferred contexts (closures, lambdas, async blocks,
    /// function literals) — they carry their own summaries but are
    /// never resolution targets.
    #[serde(default)]
    pub deferred: bool,
    /// Union of vocabulary-classified and propagated effect kinds,
    /// sorted.
    pub effects: Vec<EffectKind>,
    /// Kinds observed at this function's own vocabulary-matched call
    /// sites, sorted.
    pub direct: Vec<EffectKind>,
    /// Vocabulary-classified call sites in source order, bounded by
    /// [`MAX_EFFECT_SITES`].
    pub sites: Vec<EffectSite>,
    /// Whether `sites` was truncated at [`MAX_EFFECT_SITES`].
    #[serde(default)]
    pub sites_truncated: bool,
    /// Labels of resolved same-scope callees whose summaries
    /// contributed effects, sorted.
    pub propagated_from: Vec<String>,
}

/// Result of [`effect_analysis`]: per-function summaries plus
/// scope-level resolution statistics.
#[derive(Debug, Clone, Default)]
pub struct EffectSummarySet {
    /// One summary per graph with a non-empty effect set, in input
    /// order.
    pub summaries: Vec<FunctionEffects>,
    /// Input-graph index each summary describes, aligned with
    /// `summaries`.
    pub graph_indices: Vec<usize>,
    /// Call records in scope whose callee resolved to no analyzed
    /// function (external callees, dynamic dispatch, unmodeled
    /// syntax).
    pub unresolved_calls: usize,
    /// Call records whose callee matched more than one analyzed
    /// function — they propagated to no function.
    pub ambiguous_calls: usize,
    /// Stated assumptions the summaries rely on.
    pub assumptions: Vec<String>,
}

/// Cap on recorded [`EffectSite`]s per function summary.
const MAX_EFFECT_SITES: usize = 32;

/// Whether vocabulary `entry` matches `callee` text. Entries ending
/// in `::` or `.` are path prefixes matched literally; all other
/// entries match the callee's trailing `::`/`.`-separated segments, so
/// `fs::read` matches `std::fs::read` and `read` matches both `read(...)`
/// and `x.read(...)`.
fn vocab_entry_matches(entry: &str, callee: &str) -> bool {
    if entry.ends_with("::") || entry.ends_with('.') {
        return callee.starts_with(entry);
    }
    if callee == entry {
        return true;
    }
    match callee.strip_suffix(entry) {
        Some(rest) => rest.ends_with("::") || rest.ends_with('.'),
        None => false,
    }
}

type VocabTable = &'static [(&'static str, EffectKind)];

const V_RUST: VocabTable = &[
    // I/O — std I/O, filesystem, network, process, and environment
    // modules plus the unqualified aliases `use` commonly brings into
    // scope.
    ("std::io::", EffectKind::Io),
    ("std::fs::", EffectKind::Io),
    ("std::net::", EffectKind::Io),
    ("std::process::", EffectKind::Io),
    ("std::env::", EffectKind::Io),
    ("io::", EffectKind::Io),
    ("fs::", EffectKind::Io),
    ("net::", EffectKind::Io),
    ("process::", EffectKind::Io),
    ("env::", EffectKind::Io),
    ("open", EffectKind::Io),
    ("close", EffectKind::Io),
    ("read", EffectKind::Io),
    ("write", EffectKind::Io),
    ("read_to_string", EffectKind::Io),
    ("read_to_end", EffectKind::Io),
    ("read_line", EffectKind::Io),
    ("write_all", EffectKind::Io),
    ("getenv", EffectKind::Io),
    ("setenv", EffectKind::Io),
    ("putenv", EffectKind::Io),
    ("unsetenv", EffectKind::Io),
    // Allocation — explicit allocator API, smart-pointer/container
    // constructors that allocate, `with_capacity` builders, and the
    // libc allocator family reachable via FFI.
    ("std::alloc::", EffectKind::Allocation),
    ("Box::new", EffectKind::Allocation),
    ("Rc::new", EffectKind::Allocation),
    ("Arc::new", EffectKind::Allocation),
    ("with_capacity", EffectKind::Allocation),
    ("malloc", EffectKind::Allocation),
    ("calloc", EffectKind::Allocation),
    ("realloc", EffectKind::Allocation),
    ("free", EffectKind::Allocation),
    ("aligned_alloc", EffectKind::Allocation),
    ("posix_memalign", EffectKind::Allocation),
    ("memalign", EffectKind::Allocation),
    ("valloc", EffectKind::Allocation),
    ("strdup", EffectKind::Allocation),
    ("strndup", EffectKind::Allocation),
    // Locks/synchronization — std::sync types plus lock/unlock leaf
    // methods (mutexes, file locks, parking_lot-style APIs) and
    // thread park/unpark.
    ("std::sync::Mutex::", EffectKind::Lock),
    ("std::sync::RwLock::", EffectKind::Lock),
    ("std::sync::Condvar::", EffectKind::Lock),
    ("std::sync::Barrier::", EffectKind::Lock),
    ("std::sync::Once::", EffectKind::Lock),
    ("std::sync::mpsc::", EffectKind::Lock),
    ("lock", EffectKind::Lock),
    ("unlock", EffectKind::Lock),
    ("try_lock", EffectKind::Lock),
    ("park", EffectKind::Lock),
    ("unpark", EffectKind::Lock),
];

const V_PY: VocabTable = &[
    // I/O — builtins, os/subprocess/shutil file+process APIs, network
    // and database clients, logging, compression/archive libs, and
    // the io module.
    ("open", EffectKind::Io),
    ("print", EffectKind::Io),
    ("input", EffectKind::Io),
    ("pprint.", EffectKind::Io),
    ("os.system", EffectKind::Io),
    ("os.popen", EffectKind::Io),
    ("os.spawnl", EffectKind::Io),
    ("os.spawnv", EffectKind::Io),
    ("os.spawnlp", EffectKind::Io),
    ("os.spawnvp", EffectKind::Io),
    ("os.execl", EffectKind::Io),
    ("os.execv", EffectKind::Io),
    ("os.execlp", EffectKind::Io),
    ("os.execvp", EffectKind::Io),
    ("os.execvpe", EffectKind::Io),
    ("os._exit", EffectKind::Io),
    ("os.abort", EffectKind::Io),
    ("os.remove", EffectKind::Io),
    ("os.removedirs", EffectKind::Io),
    ("os.rename", EffectKind::Io),
    ("os.replace", EffectKind::Io),
    ("os.unlink", EffectKind::Io),
    ("os.mkdir", EffectKind::Io),
    ("os.makedirs", EffectKind::Io),
    ("os.rmdir", EffectKind::Io),
    ("os.chmod", EffectKind::Io),
    ("os.chown", EffectKind::Io),
    ("os.chflags", EffectKind::Io),
    ("os.lchmod", EffectKind::Io),
    ("os.lchown", EffectKind::Io),
    ("os.utime", EffectKind::Io),
    ("os.truncate", EffectKind::Io),
    ("os.link", EffectKind::Io),
    ("os.symlink", EffectKind::Io),
    ("os.readlink", EffectKind::Io),
    ("os.listdir", EffectKind::Io),
    ("os.scandir", EffectKind::Io),
    ("os.walk", EffectKind::Io),
    ("os.fwalk", EffectKind::Io),
    ("os.open", EffectKind::Io),
    ("os.read", EffectKind::Io),
    ("os.write", EffectKind::Io),
    ("os.close", EffectKind::Io),
    ("os.pread", EffectKind::Io),
    ("os.pwrite", EffectKind::Io),
    ("os.lseek", EffectKind::Io),
    ("os.dup", EffectKind::Io),
    ("os.dup2", EffectKind::Io),
    ("os.pipe", EffectKind::Io),
    ("os.getcwd", EffectKind::Io),
    ("os.chdir", EffectKind::Io),
    ("os.getenv", EffectKind::Io),
    ("os.putenv", EffectKind::Io),
    ("os.unsetenv", EffectKind::Io),
    ("os.clearenv", EffectKind::Io),
    ("subprocess.", EffectKind::Io),
    ("shutil.", EffectKind::Io),
    ("socket.", EffectKind::Io),
    ("requests.", EffectKind::Io),
    ("urllib.", EffectKind::Io),
    ("http.", EffectKind::Io),
    ("ftplib.", EffectKind::Io),
    ("smtplib.", EffectKind::Io),
    ("telnetlib.", EffectKind::Io),
    ("logging.", EffectKind::Io),
    ("tempfile.", EffectKind::Io),
    ("gzip.", EffectKind::Io),
    ("bz2.", EffectKind::Io),
    ("lzma.", EffectKind::Io),
    ("zipfile.", EffectKind::Io),
    ("tarfile.", EffectKind::Io),
    ("sqlite3.", EffectKind::Io),
    ("sqlalchemy.", EffectKind::Io),
    ("pymysql.", EffectKind::Io),
    ("psycopg.", EffectKind::Io),
    ("psycopg2.", EffectKind::Io),
    ("mysql.", EffectKind::Io),
    ("redis.", EffectKind::Io),
    ("sys.exit", EffectKind::Io),
    ("sys.stdout.", EffectKind::Io),
    ("sys.stderr.", EffectKind::Io),
    ("sys.stdin.", EffectKind::Io),
    ("io.", EffectKind::Io),
    // Distinctive pathlib/file-method leaves.
    ("read_text", EffectKind::Io),
    ("write_text", EffectKind::Io),
    ("read_bytes", EffectKind::Io),
    ("write_bytes", EffectKind::Io),
    ("iterdir", EffectKind::Io),
    // Locks/synchronization — threading primitives by name and
    // acquire/release/wait leaves (mutexes, semaphores, conditions,
    // events, barriers).
    ("acquire", EffectKind::Lock),
    ("release", EffectKind::Lock),
    ("wait", EffectKind::Lock),
    ("notify", EffectKind::Lock),
    ("notify_all", EffectKind::Lock),
    ("Lock", EffectKind::Lock),
    ("RLock", EffectKind::Lock),
    ("Condition", EffectKind::Lock),
    ("Semaphore", EffectKind::Lock),
    ("BoundedSemaphore", EffectKind::Lock),
    ("Event", EffectKind::Lock),
    ("Barrier", EffectKind::Lock),
    ("allocate_lock", EffectKind::Lock),
];

const V_GO: VocabTable = &[
    // I/O — fmt print/scan families, log/slog, net/http clients,
    // os file+env+process APIs, io helpers, exec, sql clients, and
    // stream read/write/close leaves.
    ("fmt.Print", EffectKind::Io),
    ("fmt.Println", EffectKind::Io),
    ("fmt.Printf", EffectKind::Io),
    ("fmt.Fprint", EffectKind::Io),
    ("fmt.Fprintf", EffectKind::Io),
    ("fmt.Fprintln", EffectKind::Io),
    ("fmt.Scan", EffectKind::Io),
    ("fmt.Scanf", EffectKind::Io),
    ("fmt.Scanln", EffectKind::Io),
    ("fmt.Fscan", EffectKind::Io),
    ("fmt.Fscanf", EffectKind::Io),
    ("fmt.Fscanln", EffectKind::Io),
    ("log.", EffectKind::Io),
    ("slog.", EffectKind::Io),
    ("net.", EffectKind::Io),
    ("http.", EffectKind::Io),
    ("https.", EffectKind::Io),
    ("tls.", EffectKind::Io),
    ("grpc.", EffectKind::Io),
    ("io.", EffectKind::Io),
    ("exec.", EffectKind::Io),
    ("os.Open", EffectKind::Io),
    ("os.OpenFile", EffectKind::Io),
    ("os.Create", EffectKind::Io),
    ("os.Read", EffectKind::Io),
    ("os.Write", EffectKind::Io),
    ("os.Close", EffectKind::Io),
    ("os.Remove", EffectKind::Io),
    ("os.RemoveAll", EffectKind::Io),
    ("os.Rename", EffectKind::Io),
    ("os.Mkdir", EffectKind::Io),
    ("os.MkdirAll", EffectKind::Io),
    ("os.Chmod", EffectKind::Io),
    ("os.Chown", EffectKind::Io),
    ("os.Chtimes", EffectKind::Io),
    ("os.Symlink", EffectKind::Io),
    ("os.Link", EffectKind::Io),
    ("os.Truncate", EffectKind::Io),
    ("os.Exit", EffectKind::Io),
    ("os.StartProcess", EffectKind::Io),
    ("os.FindProcess", EffectKind::Io),
    ("os.Getenv", EffectKind::Io),
    ("os.Setenv", EffectKind::Io),
    ("os.Unsetenv", EffectKind::Io),
    ("os.Clearenv", EffectKind::Io),
    ("os.Environ", EffectKind::Io),
    ("os.ReadFile", EffectKind::Io),
    ("os.WriteFile", EffectKind::Io),
    ("os.ReadDir", EffectKind::Io),
    ("os.Stat", EffectKind::Io),
    ("os.Lstat", EffectKind::Io),
    ("os.Getwd", EffectKind::Io),
    ("os.Chdir", EffectKind::Io),
    ("os.Hostname", EffectKind::Io),
    ("Query", EffectKind::Io),
    ("QueryRow", EffectKind::Io),
    ("Exec", EffectKind::Io),
    ("Prepare", EffectKind::Io),
    ("Ping", EffectKind::Io),
    ("Execute", EffectKind::Io),
    ("ExecuteTemplate", EffectKind::Io),
    ("Read", EffectKind::Io),
    ("Write", EffectKind::Io),
    ("Close", EffectKind::Io),
    // Allocation — the make/new builtins.
    ("make", EffectKind::Allocation),
    ("new", EffectKind::Allocation),
    // Locks/synchronization — sync primitives and blocking waits.
    ("Lock", EffectKind::Lock),
    ("Unlock", EffectKind::Lock),
    ("TryLock", EffectKind::Lock),
    ("TryRLock", EffectKind::Lock),
    ("RLock", EffectKind::Lock),
    ("RUnlock", EffectKind::Lock),
    ("Wait", EffectKind::Lock),
];

/// C library surface shared by C and C++ lowerings. `wait` is I/O
/// (process wait); C++ `condition_variable`/`future` waits inherit it
/// — see [`V_CPP`].
const V_C: VocabTable = &[
    // Standard I/O and formatted output.
    ("printf", EffectKind::Io),
    ("fprintf", EffectKind::Io),
    ("sprintf", EffectKind::Io),
    ("snprintf", EffectKind::Io),
    ("vprintf", EffectKind::Io),
    ("vfprintf", EffectKind::Io),
    ("vsprintf", EffectKind::Io),
    ("vsnprintf", EffectKind::Io),
    ("dprintf", EffectKind::Io),
    ("vdprintf", EffectKind::Io),
    ("asprintf", EffectKind::Io),
    ("puts", EffectKind::Io),
    ("putchar", EffectKind::Io),
    ("fputs", EffectKind::Io),
    ("fputc", EffectKind::Io),
    ("putc", EffectKind::Io),
    ("getc", EffectKind::Io),
    ("getchar", EffectKind::Io),
    ("ungetc", EffectKind::Io),
    ("perror", EffectKind::Io),
    ("err", EffectKind::Io),
    ("errx", EffectKind::Io),
    ("warn", EffectKind::Io),
    ("warnx", EffectKind::Io),
    ("verr", EffectKind::Io),
    ("verrx", EffectKind::Io),
    ("vwarn", EffectKind::Io),
    ("vwarnx", EffectKind::Io),
    ("error", EffectKind::Io),
    ("error_at_line", EffectKind::Io),
    // File and directory operations.
    ("fopen", EffectKind::Io),
    ("fopen64", EffectKind::Io),
    ("fdopen", EffectKind::Io),
    ("freopen", EffectKind::Io),
    ("fclose", EffectKind::Io),
    ("fflush", EffectKind::Io),
    ("fread", EffectKind::Io),
    ("fwrite", EffectKind::Io),
    ("fgets", EffectKind::Io),
    ("fgetc", EffectKind::Io),
    ("fseek", EffectKind::Io),
    ("ftell", EffectKind::Io),
    ("rewind", EffectKind::Io),
    ("feof", EffectKind::Io),
    ("ferror", EffectKind::Io),
    ("clearerr", EffectKind::Io),
    ("tmpfile", EffectKind::Io),
    ("tmpnam", EffectKind::Io),
    ("mkstemp", EffectKind::Io),
    ("mkostemp", EffectKind::Io),
    ("mkdtemp", EffectKind::Io),
    ("open", EffectKind::Io),
    ("open64", EffectKind::Io),
    ("openat", EffectKind::Io),
    ("openat64", EffectKind::Io),
    ("creat", EffectKind::Io),
    ("close", EffectKind::Io),
    ("read", EffectKind::Io),
    ("write", EffectKind::Io),
    ("pread", EffectKind::Io),
    ("pwrite", EffectKind::Io),
    ("pread64", EffectKind::Io),
    ("pwrite64", EffectKind::Io),
    ("readv", EffectKind::Io),
    ("writev", EffectKind::Io),
    ("preadv", EffectKind::Io),
    ("pwritev", EffectKind::Io),
    ("lseek", EffectKind::Io),
    ("dup", EffectKind::Io),
    ("dup2", EffectKind::Io),
    ("dup3", EffectKind::Io),
    ("pipe", EffectKind::Io),
    ("pipe2", EffectKind::Io),
    ("remove", EffectKind::Io),
    ("rename", EffectKind::Io),
    ("renameat", EffectKind::Io),
    ("unlink", EffectKind::Io),
    ("unlinkat", EffectKind::Io),
    ("mkdir", EffectKind::Io),
    ("mkdirat", EffectKind::Io),
    ("rmdir", EffectKind::Io),
    ("chdir", EffectKind::Io),
    ("fchdir", EffectKind::Io),
    ("getcwd", EffectKind::Io),
    ("chmod", EffectKind::Io),
    ("fchmod", EffectKind::Io),
    ("chown", EffectKind::Io),
    ("fchown", EffectKind::Io),
    ("lchown", EffectKind::Io),
    ("truncate", EffectKind::Io),
    ("ftruncate", EffectKind::Io),
    ("fallocate", EffectKind::Io),
    ("sync", EffectKind::Io),
    ("fsync", EffectKind::Io),
    ("fdatasync", EffectKind::Io),
    ("syncfs", EffectKind::Io),
    ("msync", EffectKind::Io),
    ("stat", EffectKind::Io),
    ("fstat", EffectKind::Io),
    ("lstat", EffectKind::Io),
    ("fstatat", EffectKind::Io),
    ("statx", EffectKind::Io),
    ("access", EffectKind::Io),
    ("faccessat", EffectKind::Io),
    ("euidaccess", EffectKind::Io),
    ("opendir", EffectKind::Io),
    ("fdopendir", EffectKind::Io),
    ("readdir", EffectKind::Io),
    ("readdir_r", EffectKind::Io),
    ("readdir64", EffectKind::Io),
    ("closedir", EffectKind::Io),
    ("rewinddir", EffectKind::Io),
    ("scandir", EffectKind::Io),
    ("scandirat", EffectKind::Io),
    ("alphasort", EffectKind::Io),
    ("versionsort", EffectKind::Io),
    ("ftw", EffectKind::Io),
    ("nftw", EffectKind::Io),
    ("nftw64", EffectKind::Io),
    ("glob", EffectKind::Io),
    ("glob64", EffectKind::Io),
    ("globfree", EffectKind::Io),
    ("realpath", EffectKind::Io),
    ("canonicalize_file_name", EffectKind::Io),
    ("readlink", EffectKind::Io),
    ("readlinkat", EffectKind::Io),
    ("symlink", EffectKind::Io),
    ("symlinkat", EffectKind::Io),
    ("link", EffectKind::Io),
    ("linkat", EffectKind::Io),
    ("mknod", EffectKind::Io),
    ("mknodat", EffectKind::Io),
    // Process, environment, and dynamic loading.
    ("system", EffectKind::Io),
    ("popen", EffectKind::Io),
    ("pclose", EffectKind::Io),
    ("fork", EffectKind::Io),
    ("vfork", EffectKind::Io),
    ("execv", EffectKind::Io),
    ("execve", EffectKind::Io),
    ("execvp", EffectKind::Io),
    ("execvpe", EffectKind::Io),
    ("execl", EffectKind::Io),
    ("execlp", EffectKind::Io),
    ("execle", EffectKind::Io),
    ("fexecve", EffectKind::Io),
    ("posix_spawn", EffectKind::Io),
    ("posix_spawnp", EffectKind::Io),
    ("wait", EffectKind::Io),
    ("waitpid", EffectKind::Io),
    ("waitid", EffectKind::Io),
    ("wait3", EffectKind::Io),
    ("wait4", EffectKind::Io),
    ("kill", EffectKind::Io),
    ("raise", EffectKind::Io),
    ("abort", EffectKind::Io),
    ("exit", EffectKind::Io),
    ("_exit", EffectKind::Io),
    ("_Exit", EffectKind::Io),
    ("quick_exit", EffectKind::Io),
    ("atexit", EffectKind::Io),
    ("on_exit", EffectKind::Io),
    ("getenv", EffectKind::Io),
    ("secure_getenv", EffectKind::Io),
    ("setenv", EffectKind::Io),
    ("putenv", EffectKind::Io),
    ("unsetenv", EffectKind::Io),
    ("clearenv", EffectKind::Io),
    ("sysconf", EffectKind::Io),
    ("pathconf", EffectKind::Io),
    ("fpathconf", EffectKind::Io),
    ("confstr", EffectKind::Io),
    ("syslog", EffectKind::Io),
    ("closelog", EffectKind::Io),
    ("openlog", EffectKind::Io),
    ("setlogmask", EffectKind::Io),
    ("dlopen", EffectKind::Io),
    ("dlmopen", EffectKind::Io),
    ("dlclose", EffectKind::Io),
    ("dlsym", EffectKind::Io),
    ("dlvsym", EffectKind::Io),
    ("dladdr", EffectKind::Io),
    ("dlerror", EffectKind::Io),
    // Sockets and name resolution.
    ("socket", EffectKind::Io),
    ("socketpair", EffectKind::Io),
    ("connect", EffectKind::Io),
    ("bind", EffectKind::Io),
    ("listen", EffectKind::Io),
    ("accept", EffectKind::Io),
    ("accept4", EffectKind::Io),
    ("getsockname", EffectKind::Io),
    ("getpeername", EffectKind::Io),
    ("getsockopt", EffectKind::Io),
    ("setsockopt", EffectKind::Io),
    ("send", EffectKind::Io),
    ("sendto", EffectKind::Io),
    ("sendmsg", EffectKind::Io),
    ("sendmmsg", EffectKind::Io),
    ("recv", EffectKind::Io),
    ("recvfrom", EffectKind::Io),
    ("recvmsg", EffectKind::Io),
    ("recvmmsg", EffectKind::Io),
    ("shutdown", EffectKind::Io),
    ("gethostbyname", EffectKind::Io),
    ("gethostbyaddr", EffectKind::Io),
    ("getaddrinfo", EffectKind::Io),
    ("getnameinfo", EffectKind::Io),
    ("freeaddrinfo", EffectKind::Io),
    ("gai_strerror", EffectKind::Io),
    ("gethostname", EffectKind::Io),
    ("sethostname", EffectKind::Io),
    ("if_nametoindex", EffectKind::Io),
    ("if_indextoname", EffectKind::Io),
    ("if_nameindex", EffectKind::Io),
    ("if_freenameindex", EffectKind::Io),
    ("getifaddrs", EffectKind::Io),
    ("freeifaddrs", EffectKind::Io),
    ("res_init", EffectKind::Io),
    ("res_query", EffectKind::Io),
    ("res_search", EffectKind::Io),
    ("herror", EffectKind::Io),
    ("hstrerror", EffectKind::Io),
    // Terminal I/O.
    ("isatty", EffectKind::Io),
    ("ttyname", EffectKind::Io),
    ("ttyname_r", EffectKind::Io),
    ("ctermid", EffectKind::Io),
    ("tcgetattr", EffectKind::Io),
    ("tcsetattr", EffectKind::Io),
    ("tcflow", EffectKind::Io),
    ("tcflush", EffectKind::Io),
    ("tcsendbreak", EffectKind::Io),
    ("cfmakeraw", EffectKind::Io),
    ("cfsetispeed", EffectKind::Io),
    ("cfsetospeed", EffectKind::Io),
    ("cfgetispeed", EffectKind::Io),
    ("cfgetospeed", EffectKind::Io),
    ("tcgetpgrp", EffectKind::Io),
    ("tcsetpgrp", EffectKind::Io),
    ("posix_openpt", EffectKind::Io),
    ("grantpt", EffectKind::Io),
    ("unlockpt", EffectKind::Io),
    ("ptsname", EffectKind::Io),
    ("ptsname_r", EffectKind::Io),
    // Clock/time access.
    ("time", EffectKind::Io),
    ("times", EffectKind::Io),
    ("clock_gettime", EffectKind::Io),
    ("clock_settime", EffectKind::Io),
    ("gettimeofday", EffectKind::Io),
    ("settimeofday", EffectKind::Io),
    ("adjtime", EffectKind::Io),
    ("adjtimex", EffectKind::Io),
    ("stime", EffectKind::Io),
    ("ftime", EffectKind::Io),
    ("getdate", EffectKind::Io),
    // Allocation — libc allocators, the strdup family, and asprintf
    // (which is also formatted output — listed under I/O above).
    ("malloc", EffectKind::Allocation),
    ("calloc", EffectKind::Allocation),
    ("realloc", EffectKind::Allocation),
    ("free", EffectKind::Allocation),
    ("aligned_alloc", EffectKind::Allocation),
    ("posix_memalign", EffectKind::Allocation),
    ("memalign", EffectKind::Allocation),
    ("valloc", EffectKind::Allocation),
    ("pvalloc", EffectKind::Allocation),
    ("malloc_usable_size", EffectKind::Allocation),
    ("mallinfo", EffectKind::Allocation),
    ("mallinfo2", EffectKind::Allocation),
    ("malloc_stats", EffectKind::Allocation),
    ("malloc_trim", EffectKind::Allocation),
    ("strdup", EffectKind::Allocation),
    ("strndup", EffectKind::Allocation),
    ("strdupa", EffectKind::Allocation),
    ("strndupa", EffectKind::Allocation),
    ("memdup", EffectKind::Allocation),
    ("asprintf", EffectKind::Allocation),
    ("alloca", EffectKind::Allocation),
    // Locks/synchronization — POSIX threads, C11 threads, semaphores,
    // conditions, barriers, spinlocks, rwlocks, and stdio locking.
    ("pthread_mutex_lock", EffectKind::Lock),
    ("pthread_mutex_unlock", EffectKind::Lock),
    ("pthread_mutex_trylock", EffectKind::Lock),
    ("pthread_mutex_timedlock", EffectKind::Lock),
    ("pthread_mutex_init", EffectKind::Lock),
    ("pthread_mutex_destroy", EffectKind::Lock),
    ("pthread_mutex_consistent", EffectKind::Lock),
    ("pthread_mutexattr_init", EffectKind::Lock),
    ("pthread_mutexattr_destroy", EffectKind::Lock),
    ("pthread_rwlock_rdlock", EffectKind::Lock),
    ("pthread_rwlock_wrlock", EffectKind::Lock),
    ("pthread_rwlock_unlock", EffectKind::Lock),
    ("pthread_rwlock_tryrdlock", EffectKind::Lock),
    ("pthread_rwlock_trywrlock", EffectKind::Lock),
    ("pthread_rwlock_init", EffectKind::Lock),
    ("pthread_rwlock_destroy", EffectKind::Lock),
    ("pthread_rwlockattr_init", EffectKind::Lock),
    ("pthread_rwlockattr_destroy", EffectKind::Lock),
    ("pthread_spin_lock", EffectKind::Lock),
    ("pthread_spin_unlock", EffectKind::Lock),
    ("pthread_spin_trylock", EffectKind::Lock),
    ("pthread_spin_init", EffectKind::Lock),
    ("pthread_spin_destroy", EffectKind::Lock),
    ("pthread_cond_wait", EffectKind::Lock),
    ("pthread_cond_timedwait", EffectKind::Lock),
    ("pthread_cond_signal", EffectKind::Lock),
    ("pthread_cond_broadcast", EffectKind::Lock),
    ("pthread_cond_init", EffectKind::Lock),
    ("pthread_cond_destroy", EffectKind::Lock),
    ("pthread_barrier_wait", EffectKind::Lock),
    ("pthread_barrier_init", EffectKind::Lock),
    ("pthread_barrier_destroy", EffectKind::Lock),
    ("pthread_once", EffectKind::Lock),
    ("mtx_lock", EffectKind::Lock),
    ("mtx_unlock", EffectKind::Lock),
    ("mtx_trylock", EffectKind::Lock),
    ("mtx_timedlock", EffectKind::Lock),
    ("mtx_init", EffectKind::Lock),
    ("mtx_destroy", EffectKind::Lock),
    ("sem_wait", EffectKind::Lock),
    ("sem_trywait", EffectKind::Lock),
    ("sem_timedwait", EffectKind::Lock),
    ("sem_post", EffectKind::Lock),
    ("sem_init", EffectKind::Lock),
    ("sem_destroy", EffectKind::Lock),
    ("sem_open", EffectKind::Lock),
    ("sem_close", EffectKind::Lock),
    ("sem_unlink", EffectKind::Lock),
    ("flockfile", EffectKind::Lock),
    ("funlockfile", EffectKind::Lock),
    ("lockf", EffectKind::Lock),
    ("lockf64", EffectKind::Lock),
    ("sleep", EffectKind::Lock),
    ("usleep", EffectKind::Lock),
    ("nanosleep", EffectKind::Lock),
    ("clock_nanosleep", EffectKind::Lock),
];

/// C++-only additions layered on [`V_C`]: synchronization wrappers and
/// smart-pointer factories. `new`/`delete` expressions are not
/// recorded as calls by the C++ lowering, so they cannot be
/// classified.
const V_CPP: VocabTable = &[
    ("lock", EffectKind::Lock),
    ("unlock", EffectKind::Lock),
    ("try_lock", EffectKind::Lock),
    ("unique_lock", EffectKind::Lock),
    ("shared_lock", EffectKind::Lock),
    ("lock_guard", EffectKind::Lock),
    ("scoped_lock", EffectKind::Lock),
    ("wait", EffectKind::Lock),
    ("notify_one", EffectKind::Lock),
    ("notify_all", EffectKind::Lock),
    ("join", EffectKind::Lock),
    ("sleep_for", EffectKind::Lock),
    ("sleep_until", EffectKind::Lock),
    ("make_shared", EffectKind::Allocation),
    ("make_unique", EffectKind::Allocation),
    ("allocate_shared", EffectKind::Allocation),
    ("allocate_unique", EffectKind::Allocation),
];

const V_JS: VocabTable = &[
    // I/O — console, node fs/http/net/child_process/process modules,
    // browser dialogs and web storage, and common fs method leaves.
    ("console.", EffectKind::Io),
    ("fs.", EffectKind::Io),
    ("http.", EffectKind::Io),
    ("https.", EffectKind::Io),
    ("net.", EffectKind::Io),
    ("tls.", EffectKind::Io),
    ("dgram.", EffectKind::Io),
    ("child_process.", EffectKind::Io),
    ("localStorage.", EffectKind::Io),
    ("sessionStorage.", EffectKind::Io),
    ("indexedDB.", EffectKind::Io),
    ("process.exit", EffectKind::Io),
    ("process.kill", EffectKind::Io),
    ("process.abort", EffectKind::Io),
    ("process.chdir", EffectKind::Io),
    ("process.dlopen", EffectKind::Io),
    ("process.binding", EffectKind::Io),
    ("fetch", EffectKind::Io),
    ("XMLHttpRequest", EffectKind::Io),
    ("WebSocket", EffectKind::Io),
    ("EventSource", EffectKind::Io),
    ("alert", EffectKind::Io),
    ("confirm", EffectKind::Io),
    ("prompt", EffectKind::Io),
    ("require", EffectKind::Io),
    ("import", EffectKind::Io),
    ("readFileSync", EffectKind::Io),
    ("writeFileSync", EffectKind::Io),
    ("readFile", EffectKind::Io),
    ("writeFile", EffectKind::Io),
    ("appendFile", EffectKind::Io),
    ("appendFileSync", EffectKind::Io),
    ("readdir", EffectKind::Io),
    ("readdirSync", EffectKind::Io),
    ("existsSync", EffectKind::Io),
    ("unlink", EffectKind::Io),
    ("unlinkSync", EffectKind::Io),
    ("mkdir", EffectKind::Io),
    ("mkdirSync", EffectKind::Io),
    ("rmdir", EffectKind::Io),
    ("rmdirSync", EffectKind::Io),
    ("rm", EffectKind::Io),
    ("rmSync", EffectKind::Io),
    ("rename", EffectKind::Io),
    ("renameSync", EffectKind::Io),
    ("copyFile", EffectKind::Io),
    ("copyFileSync", EffectKind::Io),
    ("stat", EffectKind::Io),
    ("statSync", EffectKind::Io),
    ("lstat", EffectKind::Io),
    ("lstatSync", EffectKind::Io),
    ("access", EffectKind::Io),
    ("accessSync", EffectKind::Io),
    ("chmod", EffectKind::Io),
    ("chmodSync", EffectKind::Io),
    ("chown", EffectKind::Io),
    ("chownSync", EffectKind::Io),
    ("truncate", EffectKind::Io),
    ("open", EffectKind::Io),
    ("openSync", EffectKind::Io),
    ("close", EffectKind::Io),
    ("read", EffectKind::Io),
    ("write", EffectKind::Io),
    ("readSync", EffectKind::Io),
    ("writeSync", EffectKind::Io),
    ("createReadStream", EffectKind::Io),
    ("createWriteStream", EffectKind::Io),
    ("watch", EffectKind::Io),
    ("watchFile", EffectKind::Io),
    ("unwatchFile", EffectKind::Io),
    ("realpath", EffectKind::Io),
    ("realpathSync", EffectKind::Io),
    ("symlink", EffectKind::Io),
    ("symlinkSync", EffectKind::Io),
    ("link", EffectKind::Io),
    ("linkSync", EffectKind::Io),
    ("mkdtemp", EffectKind::Io),
    ("mkdtempSync", EffectKind::Io),
    ("readlink", EffectKind::Io),
    ("readlinkSync", EffectKind::Io),
    ("opendir", EffectKind::Io),
    ("opendirSync", EffectKind::Io),
    // Allocation — buffer/array-buffer constructors.
    ("ArrayBuffer", EffectKind::Allocation),
    ("SharedArrayBuffer", EffectKind::Allocation),
    ("Buffer.alloc", EffectKind::Allocation),
    ("Buffer.from", EffectKind::Allocation),
    ("Buffer.concat", EffectKind::Allocation),
];

const V_JAVA: VocabTable = &[
    // I/O — System streams, java.io/nio/net/sql prefixes (constructor
    // callees carry qualified type text), Files./Paths. prefixes via
    // the receiver-joined candidate, and common stream/file/JDBC
    // method leaves (Java method calls record the bare method name).
    ("System.out.", EffectKind::Io),
    ("System.err.", EffectKind::Io),
    ("System.in.", EffectKind::Io),
    ("System.exit", EffectKind::Io),
    ("System.getenv", EffectKind::Io),
    ("System.console", EffectKind::Io),
    ("java.io.", EffectKind::Io),
    ("java.nio.", EffectKind::Io),
    ("java.net.", EffectKind::Io),
    ("javax.net.", EffectKind::Io),
    ("java.sql.", EffectKind::Io),
    ("java.rmi.", EffectKind::Io),
    ("Files.", EffectKind::Io),
    ("Paths.", EffectKind::Io),
    ("println", EffectKind::Io),
    ("print", EffectKind::Io),
    ("printf", EffectKind::Io),
    ("printStackTrace", EffectKind::Io),
    ("readLine", EffectKind::Io),
    ("read", EffectKind::Io),
    ("write", EffectKind::Io),
    ("close", EffectKind::Io),
    ("flush", EffectKind::Io),
    ("open", EffectKind::Io),
    ("skip", EffectKind::Io),
    ("transferTo", EffectKind::Io),
    ("readAllBytes", EffectKind::Io),
    ("readAllLines", EffectKind::Io),
    ("readString", EffectKind::Io),
    ("writeString", EffectKind::Io),
    ("newInputStream", EffectKind::Io),
    ("newOutputStream", EffectKind::Io),
    ("newBufferedReader", EffectKind::Io),
    ("newBufferedWriter", EffectKind::Io),
    ("newByteChannel", EffectKind::Io),
    ("exists", EffectKind::Io),
    ("isFile", EffectKind::Io),
    ("isDirectory", EffectKind::Io),
    ("isHidden", EffectKind::Io),
    ("canRead", EffectKind::Io),
    ("canWrite", EffectKind::Io),
    ("canExecute", EffectKind::Io),
    ("mkdir", EffectKind::Io),
    ("mkdirs", EffectKind::Io),
    ("createNewFile", EffectKind::Io),
    ("renameTo", EffectKind::Io),
    ("delete", EffectKind::Io),
    ("listFiles", EffectKind::Io),
    ("setLastModified", EffectKind::Io),
    ("toRealPath", EffectKind::Io),
    ("execute", EffectKind::Io),
    ("executeQuery", EffectKind::Io),
    ("executeUpdate", EffectKind::Io),
    ("executeBatch", EffectKind::Io),
    ("prepareStatement", EffectKind::Io),
    ("prepareCall", EffectKind::Io),
    ("createStatement", EffectKind::Io),
    ("getConnection", EffectKind::Io),
    ("connect", EffectKind::Io),
    ("send", EffectKind::Io),
    ("receive", EffectKind::Io),
    // Locks/synchronization — java.util.concurrent primitives and
    // Object monitor methods. `join`/`get`/`put`/`accept` are omitted:
    // `String.join`, collection accessors, and visitor `accept` are
    // too common to classify safely.
    ("lock", EffectKind::Lock),
    ("unlock", EffectKind::Lock),
    ("tryLock", EffectKind::Lock),
    ("lockInterruptibly", EffectKind::Lock),
    ("newCondition", EffectKind::Lock),
    ("acquire", EffectKind::Lock),
    ("release", EffectKind::Lock),
    ("tryAcquire", EffectKind::Lock),
    ("tryRelease", EffectKind::Lock),
    ("await", EffectKind::Lock),
    ("signal", EffectKind::Lock),
    ("signalAll", EffectKind::Lock),
    ("countDown", EffectKind::Lock),
    ("awaitTermination", EffectKind::Lock),
    ("awaitAdvance", EffectKind::Lock),
    ("arrive", EffectKind::Lock),
    ("arriveAndAwaitAdvance", EffectKind::Lock),
    ("wait", EffectKind::Lock),
    ("notify", EffectKind::Lock),
    ("notifyAll", EffectKind::Lock),
    ("sleep", EffectKind::Lock),
];

/// Vocabulary tables for a language tag (`rust`, `python`, `go`, `c`,
/// `cpp`, `js`, `ts`, `java`). C++ checks the shared C table plus its
/// own additions; JS and TS share a table; unknown tags yield no
/// vocabulary (propagation still applies).
fn effect_vocab(language: &str) -> &'static [&'static [(&'static str, EffectKind)]] {
    match language {
        "rust" => &[V_RUST],
        "python" => &[V_PY],
        "go" => &[V_GO],
        "c" => &[V_C],
        "cpp" => &[V_C, V_CPP],
        "js" | "ts" => &[V_JS],
        "java" => &[V_JAVA],
        _ => &[],
    }
}

/// Effect kinds a recorded call contributes via the language
/// vocabulary. `rec.callee` is matched as written; when the call is a
/// receiver call whose receiver summarizes to a plain variable, the
/// joined `recv.callee` form is matched too — this recovers qualified
/// names for lowerings (e.g. Java `Files.readAllBytes(...)`, which
/// records only the method name) that keep the qualifier elsewhere.
fn call_effect_kinds(language: &str, rec: &CallRecord) -> BTreeSet<EffectKind> {
    let mut candidates: Vec<&str> = vec![rec.callee.as_str()];
    let joined;
    if rec.method {
        if let Some(Expr::Var(v)) = &rec.receiver {
            joined = format!("{v}.{}", rec.callee);
            candidates.push(joined.as_str());
        }
    }
    let mut kinds = BTreeSet::new();
    for table in effect_vocab(language) {
        for (entry, kind) in *table {
            if candidates.iter().any(|c| vocab_entry_matches(entry, c)) {
                kinds.insert(*kind);
            }
        }
    }
    kinds
}

/// Compute context-insensitive effect summaries over a set of
/// function graphs (roadmap 2D/D6 item 5 first slice).
///
/// Each graph's *direct* effects are the union of vocabulary kinds
/// over its recorded [`CallRecord`]s in reachable blocks.
/// [`FunctionEffects::effects`] additionally unions the effects of
/// resolved same-scope callees, iterated to a fixpoint so call chains
/// (`wrapper()` → `std::fs::read`) and recursion join correctly —
/// context-insensitive and variant-agnostic like
/// [`interprocedural_summaries`].
///
/// Resolution reuses the summary tables' semantics: exact entity-label
/// match first, then unique-leaf fallback; ambiguous callees propagate
/// to no function. Callees outside the analyzed scope contribute only
/// their vocabulary kinds (external calls are still classified by
/// name). Deferred contexts (closures/lambdas) get their own summaries
/// but are never resolution targets. `language` selects the
/// vocabulary (`rust`/`python`/`go`/`c`/`cpp`/`js`/`ts`/`java`); an
/// unknown tag yields propagation-only summaries.
pub fn effect_analysis<G>(graphs: &[G], language: &str) -> EffectSummarySet
where
    G: std::borrow::Borrow<FunctionGraph>,
{
    // Resolution targets: named, non-deferred graphs — the same
    // entity-carrying functions call-graph endpoints name.
    let mut full: HashMap<String, Vec<usize>> = HashMap::new();
    let mut leaf: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, g) in graphs.iter().enumerate() {
        let g = g.borrow();
        if g.name.is_empty() || g.deferred {
            continue;
        }
        full.entry(summary_label(g)).or_default().push(i);
        leaf.entry(g.name.clone()).or_default().push(i);
    }

    let n = graphs.len();
    let mut direct: Vec<BTreeSet<EffectKind>> = vec![BTreeSet::new(); n];
    let mut sites: Vec<Vec<EffectSite>> = vec![Vec::new(); n];
    let mut sites_overflow = vec![false; n];
    let mut resolved: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut unresolved_calls = 0usize;
    let mut ambiguous_calls = 0usize;

    for (i, g) in graphs.iter().enumerate() {
        let g = g.borrow();
        let reachable = reachable_blocks(g);
        let mut seen_targets: BTreeSet<usize> = BTreeSet::new();
        for block in &g.blocks {
            if !reachable[block.id] {
                continue;
            }
            for stmt in &block.statements {
                for rec in &stmt.calls {
                    let kinds = call_effect_kinds(language, rec);
                    if !kinds.is_empty() {
                        direct[i].extend(kinds.iter().copied());
                        if sites[i].len() < MAX_EFFECT_SITES {
                            sites[i].push(EffectSite {
                                callee: rec.callee.clone(),
                                kinds: kinds.iter().copied().collect(),
                                pos: rec.pos,
                            });
                        } else {
                            sites_overflow[i] = true;
                        }
                    }
                    match resolve_summary_target(&full, &leaf, &rec.callee) {
                        Ok(t) => {
                            seen_targets.insert(t);
                        }
                        Err("ambiguous") => ambiguous_calls += 1,
                        Err(_) => unresolved_calls += 1,
                    }
                }
            }
        }
        resolved[i] = seen_targets.into_iter().collect();
    }

    // Fixpoint: effects flow caller ← callee; unions are monotone over
    // a finite kind set, so this terminates (recursion included).
    let mut effects: Vec<BTreeSet<EffectKind>> = direct.clone();
    let mut changed = true;
    while changed {
        changed = false;
        for i in 0..n {
            for &t in &resolved[i] {
                let gained: Vec<EffectKind> = effects[t]
                    .iter()
                    .filter(|k| !effects[i].contains(k))
                    .copied()
                    .collect();
                if !gained.is_empty() {
                    effects[i].extend(gained);
                    changed = true;
                }
            }
        }
    }

    let mut summaries = Vec::new();
    let mut graph_indices = Vec::new();
    for (i, g) in graphs.iter().enumerate() {
        if effects[i].is_empty() {
            continue;
        }
        let g = g.borrow();
        let propagated: BTreeSet<String> = resolved[i]
            .iter()
            .filter(|&&t| !effects[t].is_empty())
            .map(|&t| summary_label(graphs[t].borrow()))
            .collect();
        summaries.push(FunctionEffects {
            function: summary_label(g),
            entity: g.function_id.clone(),
            deferred: g.deferred,
            effects: effects[i].iter().copied().collect(),
            direct: direct[i].iter().copied().collect(),
            sites: sites[i].clone(),
            sites_truncated: sites_overflow[i],
            propagated_from: propagated.into_iter().collect(),
        });
        graph_indices.push(i);
    }

    EffectSummarySet {
        summaries,
        graph_indices,
        unresolved_calls,
        ambiguous_calls,
        assumptions: vec![
            "effects are a may-analysis over recorded CallRecords: a function's effect set unions vocabulary-classified callees and resolved same-scope callees' summaries".to_string(),
            "callee classification is a per-language name-table heuristic; dynamic dispatch, function pointers, macros, operators, and unrecorded constructs contribute nothing".to_string(),
            "scope is the provided function set (one file for `strata dataflow`); calls resolving outside it rely on vocabulary classification only".to_string(),
            "context-insensitive; recursion joins to the union fixpoint; per-function variants are merged".to_string(),
            "state-mutation effects (field/element stores, collection updates) are not classified — they need the LT2 effect model".to_string(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(row: usize) -> SourcePos {
        SourcePos { row, col: 0 }
    }

    fn def(id: usize, var: &str, row: usize) -> Definition {
        Definition {
            id: DefId(id),
            variable: var.to_string(),
            pos: pos(row),
            value: None,
            rhs_is_call: false,
            uninitialized: false,
        }
    }

    /// A definition that binds without assigning (`int x;`-style
    /// declarations lowered by C/C++/Java frontends).
    fn udef(id: usize, var: &str, row: usize) -> Definition {
        Definition {
            uninitialized: true,
            ..def(id, var, row)
        }
    }

    fn use_(var: &str, row: usize) -> VariableUse {
        VariableUse {
            variable: var.to_string(),
            pos: pos(row),
        }
    }

    fn stmt(uses: Vec<VariableUse>, defs: Vec<Definition>) -> Statement {
        Statement {
            uses,
            defs,
            ..Default::default()
        }
    }

    /// Linear chain: entry defines x, uses x, redefines x, uses x.
    #[test]
    fn reaching_defs_in_straight_line_code() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                    stmt(vec![], vec![def(2, "x", 2)]),
                    stmt(vec![use_("x", 3)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = reaching_definitions(&func);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].reaching, vec![def(1, "x", 0)]);
        assert_eq!(results[1].reaching, vec![def(2, "x", 2)]);
    }

    /// Diamond: both branches define x; join sees both.
    #[test]
    fn reaching_defs_merge_at_join() {
        // 0: entry -> 1 (then), 2 (else); 1,2 -> 3 (join)
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "x", 2)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = reaching_definitions(&func);
        assert_eq!(results.len(), 1);
        let mut reaching_ids: Vec<usize> = results[0].reaching.iter().map(|d| d.id.0).collect();
        reaching_ids.sort();
        assert_eq!(reaching_ids, vec![1, 2]);
    }

    /// Loop: definition inside loop body reaches the back-edge use and
    /// the use after the loop sees both the pre-loop and in-loop defs.
    #[test]
    fn reaching_defs_across_loop_back_edge() {
        // 0 entry -> 1 (loop head) ; 1 -> 2 (body), 3 (exit)
        // 2 -> 1 ; 3 uses x
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "x", 2)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = reaching_definitions(&func);
        // use at row 1 (loop head): sees def 1 (first iter) and def 2 (later iters)
        let head_use = results.iter().find(|r| r.use_pos.row == 1).unwrap();
        let mut ids: Vec<usize> = head_use.reaching.iter().map(|d| d.id.0).collect();
        ids.sort();
        assert_eq!(ids, vec![1, 2]);
        // use after loop: same — loop may execute zero times (def 1) or more (def 2)
        let exit_use = results.iter().find(|r| r.use_pos.row == 3).unwrap();
        let mut ids: Vec<usize> = exit_use.reaching.iter().map(|d| d.id.0).collect();
        ids.sort();
        assert_eq!(ids, vec![1, 2]);
    }

    /// `x = x + 1`: the use sees the old definition, the def kills it.
    #[test]
    fn use_before_def_in_same_statement() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![def(2, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = reaching_definitions(&func);
        assert_eq!(results[0].reaching, vec![def(1, "x", 0)]);
        assert_eq!(results[1].reaching, vec![def(2, "x", 1)]);
    }

    /// A use of a variable with no reaching definition reports empty.
    #[test]
    fn use_with_no_reaching_definition() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![stmt(vec![use_("y", 0)], vec![])],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = reaching_definitions(&func);
        assert_eq!(results.len(), 1);
        assert!(results[0].reaching.is_empty());
    }

    fn names(set: &BTreeSet<String>) -> Vec<&str> {
        set.iter().map(|s| s.as_str()).collect()
    }

    /// Def-then-use inside one block with no successors: x never crosses
    /// a block boundary, so block-level live sets stay empty; the
    /// per-statement sets still show x live between its definition
    /// and its use.
    #[test]
    fn liveness_straight_line() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let live = liveness(&func);
        assert_eq!(live.len(), 1);
        // After the use, x is dead; before the def it was never live.
        assert!(names(&live[0].live_in).is_empty());
        assert!(names(&live[0].live_out).is_empty());
        // Statement granularity: x is live after stmt 0 (the def)
        // through stmt 1 (the use), then dead.
        assert_eq!(live[0].stmts.len(), 2);
        assert!(names(&live[0].stmts[0].live_in).is_empty());
        assert_eq!(names(&live[0].stmts[0].live_out), vec!["x"]);
        assert_eq!(names(&live[0].stmts[1].live_in), vec!["x"]);
        assert!(names(&live[0].stmts[1].live_out).is_empty());
        // Boundary consistency: first live_in == block live_in, last
        // live_out == block live_out.
        assert_eq!(live[0].stmts[0].live_in, live[0].live_in);
        assert_eq!(live[0].stmts.last().unwrap().live_out, live[0].live_out);
    }

    /// `x = x + 1` uses the old x: the use keeps x live before the
    /// statement even though the statement also defines x.
    #[test]
    fn liveness_stmt_use_before_def_same_statement() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![def(2, "x", 1)]),
                    stmt(vec![], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let live = liveness(&func);
        // After stmt 1 (the redefinition with self-use) x is dead;
        // before stmt 1 x is live because the statement reads it.
        assert_eq!(names(&live[0].stmts[1].live_in), vec!["x"]);
        assert!(names(&live[0].stmts[1].live_out).is_empty());
        assert_eq!(names(&live[0].stmts[2].live_in), vec![] as Vec<&str>);
    }

    /// Two blocks: def in 0, use in 1 — x is live across the edge.
    #[test]
    fn liveness_flows_backward_across_blocks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let live = liveness(&func);
        assert_eq!(names(&live[0].live_out), vec!["x"]);
        assert_eq!(names(&live[1].live_in), vec!["x"]);
        // x is killed by its definition at block 0 entry.
        assert!(names(&live[0].live_in).is_empty());
    }

    /// Diamond join: x used only on one branch stays live only there.
    #[test]
    fn liveness_branch_sensitive() {
        // 0 -> 1,2 ; 1 uses x ; 2 -> 3 ; 1 -> 3 ; 3 empty
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let live = liveness(&func);
        assert_eq!(names(&live[0].live_out), vec!["x"]); // union over successors
        assert_eq!(names(&live[1].live_in), vec!["x"]);
        assert!(names(&live[2].live_in).is_empty()); // x not live on this path
    }

    /// Loop: a variable defined before the loop and used inside stays
    /// live on the back edge.
    #[test]
    fn liveness_across_loop_back_edge() {
        // 0 def x -> 1 head ; 1 -> 2 body, 3 exit ; 2 uses x -> 1
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![use_("x", 2)], vec![])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let live = liveness(&func);
        // Head block: x live in (used in body on some iteration) and out
        // (reaches body and exit-via-head? exit doesn't use x, but body does).
        assert!(names(&live[1].live_in).contains(&"x"));
        assert!(names(&live[1].live_out).contains(&"x"));
        // After the def in block 0, x is live out but not live in.
        assert!(names(&live[0].live_in).is_empty());
        assert_eq!(names(&live[0].live_out), vec!["x"]);
    }

    /// `x = x + 1`: x is live through the statement (used then defined).
    #[test]
    fn liveness_use_then_def_same_statement() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![def(2, "x", 1)])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let live = liveness(&func);
        // Block 1 uses x before defining it: x is upward-exposed → live_in.
        assert_eq!(names(&live[1].live_in), vec!["x"]);
        // Defined in block 1, never used after: not live_out.
        assert!(names(&live[1].live_out).is_empty());
    }

    fn dead_vars(stores: &[DeadStore]) -> Vec<&str> {
        stores.iter().map(|d| d.variable.as_str()).collect()
    }

    /// A definition whose value is never read is a dead store; one that
    /// is read later is not.
    #[test]
    fn dead_store_flags_unused_definition() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![def(2, "y", 1)]),
                    stmt(
                        vec![],
                        vec![def(3, "z", 2), def(4, "_ignored", 2), def(5, "self", 2)],
                    ),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let stores = dead_stores(&func);
        // x is used at row 1, y is used... no — y is defined but never
        // used; z is never used either.
        assert_eq!(dead_vars(&stores), vec!["y", "z"]);
        assert!(stores.iter().all(|d| d.function == "f"));
    }

    /// An uninitialized declaration (`int x;`) binds the name but
    /// stores nothing: it is not a dead store even when the variable
    /// is read only after a later real assignment.
    #[test]
    fn dead_store_ignores_uninitialized_declaration() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![udef(1, "x", 0)]),
                    stmt(vec![], vec![def(2, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(dead_stores(&func).is_empty());
    }

    /// Redefinition without an intervening use kills the first store.
    #[test]
    fn dead_store_on_redefinition() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![], vec![def(2, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let stores = dead_stores(&func);
        assert_eq!(stores.len(), 1);
        assert_eq!(stores[0].pos, pos(0));
        assert_eq!(stores[0].variable, "x");
    }

    /// A store is live when its value is used in a successor block.
    #[test]
    fn dead_store_respects_cross_block_liveness() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(dead_stores(&func).is_empty());
    }

    /// `x = x + 1` as the last statement: the use reads the old value,
    /// so the new definition is dead even though x is "used".
    #[test]
    fn dead_store_use_and_def_same_statement() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![def(2, "x", 1)]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let stores = dead_stores(&func);
        assert_eq!(stores.len(), 1);
        assert_eq!(stores[0].pos, pos(1));
    }

    /// A definition inside a loop body whose value is read on the next
    /// iteration is not dead.
    #[test]
    fn dead_store_loop_carried_value() {
        // 0 -> 1 head; 1 -> 2 body, 3 exit; 2 defines x -> 1; 1 uses x
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(1, "x", 2)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(dead_stores(&func).is_empty());
    }

    /// A store that is dead on one path but used on another is live
    /// (may-liveness): only stores dead on every path are reported.
    #[test]
    fn dead_store_may_liveness_is_conservative() {
        // 0 -> 1,2 ; 1 defines x -> 3 ; 2 -> 3 ; 3 uses x
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(dead_stores(&func).is_empty());
    }

    /// Straight-line: each definition reaches the uses after it until
    /// the next definition of the same variable.
    #[test]
    fn use_def_chains_straight_line() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                    stmt(vec![], vec![def(2, "x", 2)]),
                    stmt(vec![use_("x", 3), use_("x", 4)], vec![]),
                    stmt(vec![], vec![def(3, "y", 5)]), // dead: no uses
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let chains = use_def_chains(&func);
        // Every definition gets a chain: def 3 (y) reaches no use and
        // yields an empty `uses` list — the premise evidence dead-store
        // and unused-variable findings link to (AUDIT-CLI-004).
        assert_eq!(chains.len(), 3);
        assert_eq!(chains[0].definition.id, DefId(1));
        assert_eq!(chains[0].uses.len(), 1);
        assert_eq!(chains[0].uses[0].pos, pos(1));
        assert_eq!(chains[1].definition.id, DefId(2));
        assert_eq!(chains[1].uses.len(), 2);
        assert_eq!(chains[1].uses[0].pos, pos(3));
        assert_eq!(chains[1].uses[1].pos, pos(4));
        assert_eq!(chains[2].definition.id, DefId(3));
        assert!(chains[2].uses.is_empty());
    }

    /// A definition reaching uses on multiple paths collects them all.
    #[test]
    fn use_def_chains_across_branches() {
        // 0 def x -> 1,2 ; 1,2 -> 3 use x ; 2 also redefines x -> 3
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "x", 2)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let chains = use_def_chains(&func);
        // def 1 reaches the use via block 1; def 2 via block 2.
        assert_eq!(chains.len(), 2);
        assert!(chains.iter().all(|c| c.uses.len() == 1));
        assert_eq!(chains[0].definition.id, DefId(1));
        assert_eq!(chains[1].definition.id, DefId(2));
    }

    /// Uses within a chain are sorted by position.
    #[test]
    fn use_def_chains_uses_sorted() {
        // Two uses of x in one statement, emitted out of order.
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 2), use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let chains = use_def_chains(&func);
        assert_eq!(chains.len(), 1);
        assert_eq!(chains[0].uses.len(), 2);
        assert_eq!(chains[0].uses[0].pos, pos(1));
        assert_eq!(chains[0].uses[1].pos, pos(2));
    }

    /// Both branches define x: x is available at the join.
    #[test]
    fn available_vars_when_all_paths_define() {
        // 0 -> 1 (then, defs x), 2 (else, defs x); 1,2 -> 3 (join)
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "x", 2)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_variables(&func);
        let join = avail.iter().find(|a| a.block == 3).unwrap();
        assert!(join.available_in.contains("x"));
    }

    /// Only one branch defines x: x is NOT available at the join.
    #[test]
    fn available_vars_requires_all_paths() {
        // 0 -> 1 (defs x), 2 (empty); 1,2 -> 3
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_variables(&func);
        let join = avail.iter().find(|a| a.block == 3).unwrap();
        assert!(!join.available_in.contains("x"));
        // Redefinition does not remove availability: after block 3's
        // successor defines x again it stays available.
        let entry = avail.iter().find(|a| a.block == 0).unwrap();
        assert!(entry.available_in.is_empty());
    }

    /// Loop: a variable defined before the loop stays available inside
    /// it; one defined only in the body does not reach the header's
    /// first-iteration entry... it does via the back edge only if all
    /// preds agree — the pre-header path lacks it, so it is not
    /// available at the header.
    #[test]
    fn available_vars_across_loop() {
        // 0 defs a -> 1 (head); 1 -> 2 (body defs b), 3 (exit)
        // 2 -> 1 ; 3 uses a and b
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "a", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "b", 2)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("a", 3), use_("b", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_variables(&func);
        let head = avail.iter().find(|a| a.block == 1).unwrap();
        assert!(head.available_in.contains("a"));
        // b is defined in the body but the entry->head path never
        // defines it, so it is not available at the head.
        assert!(!head.available_in.contains("b"));
        let exit = avail.iter().find(|a| a.block == 3).unwrap();
        assert!(exit.available_in.contains("a"));
        assert!(!exit.available_in.contains("b"));
    }

    /// Straight line: the last definition of x is the only one
    /// available at block exit; entry is empty.
    #[test]
    fn available_defs_straight_line() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![], vec![def(2, "x", 2)]),
                    stmt(vec![], vec![def(3, "y", 3)]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_definitions(&func);
        assert_eq!(avail.len(), 1);
        assert!(avail[0].available_in.is_empty());
        let out = &avail[0].available_out;
        // Only the last x def and the y def survive; the first x def is
        // killed by the redefinition within the block.
        assert_eq!(out.len(), 2);
        assert!(out.iter().any(|s| s.variable == "x" && s.row == 2));
        assert!(out.iter().any(|s| s.variable == "y" && s.row == 3));
    }

    /// Diamond where both branches define x differently: no single x
    /// definition reaches the join on every path, so x defs are absent
    /// from available_in — the must-counterpart of reaching definitions.
    #[test]
    fn available_defs_requires_same_def_on_all_paths() {
        // 0 -> 1 (defs x@1), 2 (defs x@2); 1,2 -> 3
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "x", 2)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_definitions(&func);
        let join = avail.iter().find(|a| a.block == 3).unwrap();
        assert!(join.available_in.is_empty());
        assert!(join.available_out.is_empty());
    }

    /// A definition dominating a branch survives to the join: def before
    /// the diamond is available inside it on every path.
    #[test]
    fn available_defs_dominating_def_survives() {
        // 0 defs x@0 -> 1,2 ; 1 redefs x@1 -> 3 ; 2 -> 3
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(2, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_definitions(&func);
        // Block 1: incoming x@0 is killed by its own redefinition.
        let b1 = avail.iter().find(|a| a.block == 1).unwrap();
        assert_eq!(b1.available_in.len(), 1);
        assert_eq!(b1.available_in[0].row, 0);
        assert_eq!(b1.available_out.len(), 1);
        assert_eq!(b1.available_out[0].row, 1);
        // Block 3 join: path via 1 carries x@1, path via 2 carries x@0 —
        // no x definition is on every path.
        let join = avail.iter().find(|a| a.block == 3).unwrap();
        assert!(join.available_in.is_empty());
    }

    /// Loop: a def before the loop is available at the header on every
    /// path; a def only inside the body is not (the entry path lacks it).
    #[test]
    fn available_defs_across_loop() {
        // 0 defs a@0 -> 1 head; 1 -> 2 body (defs b@2), 3 exit; 2 -> 1
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "a", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "b", 2)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let avail = available_definitions(&func);
        let head = avail.iter().find(|a| a.block == 1).unwrap();
        assert_eq!(head.available_in.len(), 1);
        assert_eq!(head.available_in[0].variable, "a");
        let exit = avail.iter().find(|a| a.block == 3).unwrap();
        // Exit is reachable only via head; a is available, b is not
        // (the zero-iteration path never defines it).
        assert_eq!(exit.available_in.len(), 1);
        assert_eq!(exit.available_in[0].variable, "a");
    }

    fn def_val(id: usize, var: &str, row: usize, value: Option<DefValue>) -> Definition {
        Definition {
            id: DefId(id),
            variable: var.to_string(),
            pos: pos(row),
            value,
            rhs_is_call: false,
            uninitialized: false,
        }
    }

    /// A `value: None` definition the frontend flagged as a bare-call
    /// RHS (`x = f()`) — the shape the interprocedural consumer seeds.
    fn call_rhs_def(id: usize, var: &str, row: usize) -> Definition {
        Definition {
            rhs_is_call: true,
            ..def_val(id, var, row, None)
        }
    }

    #[test]
    fn const_prop_straight_line_constants_and_copies() {
        // x = 5; y = x; use x, y -> both Const(5)
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    ),
                    stmt(
                        vec![],
                        vec![def_val(2, "y", 1, Some(DefValue::Var("x".into())))],
                    ),
                    stmt(vec![use_("x", 2), use_("y", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let facts = constant_propagation(&func);
        assert_eq!(facts.len(), 2);
        assert!(facts.iter().all(|f| f.value == ConstValue::Int(5)));
    }

    #[test]
    fn const_prop_evaluates_expr_definitions() {
        use crate::dataflow::{BinOp, Expr, UnOp};
        // x = 2 + 3 * 4 -> 14; y = x > 10 -> true; z = !y -> false;
        // w = x / 0 -> overdefined (no fact).
        let expr = |op: BinOp, l: Expr, r: Expr| Expr::Binary {
            op,
            lhs: Box::new(l),
            rhs: Box::new(r),
        };
        let lit = |i: i64| Expr::Const(ConstValue::Int(i));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            0,
                            Some(DefValue::Expr(expr(
                                BinOp::Add,
                                lit(2),
                                expr(BinOp::Mul, lit(3), lit(4)),
                            ))),
                        )],
                    ),
                    stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "y",
                            1,
                            Some(DefValue::Expr(expr(
                                BinOp::Gt,
                                Expr::Var("x".into()),
                                lit(10),
                            ))),
                        )],
                    ),
                    stmt(
                        vec![],
                        vec![def_val(
                            3,
                            "z",
                            2,
                            Some(DefValue::Expr(Expr::Unary {
                                op: UnOp::Not,
                                expr: Box::new(Expr::Var("y".into())),
                            })),
                        )],
                    ),
                    stmt(
                        vec![],
                        vec![def_val(
                            4,
                            "w",
                            3,
                            Some(DefValue::Expr(expr(
                                BinOp::Div,
                                Expr::Var("x".into()),
                                lit(0),
                            ))),
                        )],
                    ),
                    stmt(
                        vec![use_("x", 4), use_("y", 4), use_("z", 4), use_("w", 4)],
                        vec![],
                    ),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let facts = constant_propagation(&func);
        let val = |var: &str| {
            facts
                .iter()
                .find(|f| f.variable == var)
                .map(|f| f.value.clone())
        };
        assert_eq!(val("x"), Some(ConstValue::Int(14)));
        assert_eq!(val("y"), Some(ConstValue::Bool(true)));
        assert_eq!(val("z"), Some(ConstValue::Bool(false)));
        assert_eq!(val("w"), None);
    }

    /// Long chain stored in reverse topological order: the entry block
    /// sits at the end of `blocks`, so a full-sweep fixpoint propagates
    /// the constant one edge per sweep (quadratic — the shape that
    /// stalled `strata corpus run` on redis `src/cluster.c`). The
    /// worklist fixpoint must still reach the same result quickly.
    #[test]
    fn const_prop_long_reverse_ordered_chain() {
        const N: usize = 10_000;
        let mut blocks = Vec::with_capacity(N);
        for i in 0..N {
            // Chain runs N-1 -> N-2 -> ... -> 0; block 0 is the exit.
            let successors = if i == 0 { vec![] } else { vec![i - 1] };
            let statements = if i == N - 1 {
                vec![stmt(
                    vec![],
                    vec![def_val(
                        1,
                        "x",
                        0,
                        Some(DefValue::Const(ConstValue::Int(7))),
                    )],
                )]
            } else if i == 0 {
                vec![stmt(vec![use_("x", N)], vec![])]
            } else {
                vec![]
            };
            blocks.push(BasicBlock {
                id: i,
                statements,
                successors,
            });
        }
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: N - 1,
            blocks,
            branches: Vec::new(),
            ..Default::default()
        };
        let facts = constant_propagation(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].variable, "x");
        assert_eq!(facts[0].value, ConstValue::Int(7));
    }

    #[test]
    fn const_prop_join_of_differing_constants_is_overdefined() {
        // if c { x = 1 } else { x = 2 }; use x -> no fact
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![use_("c", 0)], vec![])],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            1,
                            Some(DefValue::Const(ConstValue::Int(1))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            2,
                            Some(DefValue::Const(ConstValue::Int(2))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(constant_propagation(&func).is_empty());
    }

    #[test]
    fn const_prop_same_constant_on_all_paths_survives() {
        // if c { x = 7 } else { x = 7 }; use x -> Const(7)
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![use_("c", 0)], vec![])],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            1,
                            Some(DefValue::Const(ConstValue::Int(7))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            2,
                            Some(DefValue::Const(ConstValue::Int(7))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let facts = constant_propagation(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].value, ConstValue::Int(7));
    }

    #[test]
    fn const_prop_unsummarized_def_is_overdefined() {
        // x = f() (value None); use x -> no fact
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![use_("g", 0)], vec![def_val(1, "x", 0, None)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(constant_propagation(&func).is_empty());
    }

    #[test]
    fn const_prop_unreachable_block_ignored() {
        // Block 1 is unreachable; its x = 9 must not leak into block 2.
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![
                        stmt(
                            vec![],
                            vec![def_val(
                                1,
                                "x",
                                1,
                                Some(DefValue::Const(ConstValue::Int(9))),
                            )],
                        ),
                        stmt(vec![use_("x", 2)], vec![]),
                    ],
                    successors: vec![],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(constant_propagation(&func).is_empty());
    }

    fn expr_def(id: usize, var: &str, row: usize, expr: Expr) -> Definition {
        def_val(id, var, row, Some(DefValue::Expr(expr)))
    }

    fn x_plus_y() -> Expr {
        Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Var("y".to_string())),
        }
    }

    /// Both branches compute `x + y`; it is available at the join.
    #[test]
    fn avail_exprs_available_on_all_paths() {
        // 0 entry -> 1,2 ; 1,2 -> 3 join
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![expr_def(1, "a", 1, x_plus_y())])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![expr_def(2, "b", 2, x_plus_y())])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        let join = results.iter().find(|b| b.block == 3).unwrap();
        assert_eq!(join.available_in, vec![x_plus_y()]);
        assert_eq!(join.available_out, vec![x_plus_y()]);
    }

    /// Only one branch computes `x + y`; it is not available at the join.
    #[test]
    fn avail_exprs_not_available_on_one_path() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![expr_def(1, "a", 1, x_plus_y())])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        let join = results.iter().find(|b| b.block == 3).unwrap();
        assert!(join.available_in.is_empty());
    }

    /// Redefining an operand kills the expression.
    #[test]
    fn avail_exprs_killed_by_operand_redefinition() {
        // 0: a = x + y ; x = 1 ; -> 1 uses nothing
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![expr_def(1, "a", 0, x_plus_y())]),
                    stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            1,
                            Some(DefValue::Const(ConstValue::Int(1))),
                        )],
                    ),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        assert!(results[0].available_out.is_empty());
    }

    /// `x = x + 1` does not leave `x + 1` available (operand changed).
    #[test]
    fn avail_exprs_self_referential_def_not_available() {
        let inc = || Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Const(ConstValue::Int(1))),
        };
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![stmt(vec![], vec![expr_def(1, "x", 0, inc())])],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        assert!(results[0].available_out.is_empty());
    }

    /// A later definition recomputing an available expression is
    /// reported; a first-time computation is not.
    #[test]
    fn avail_exprs_reports_recomputation() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![expr_def(1, "a", 0, x_plus_y())]),
                    stmt(vec![], vec![expr_def(2, "b", 1, x_plus_y())]),
                    stmt(vec![], vec![expr_def(3, "c", 2, x_plus_y())]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        assert_eq!(results[0].available_out, vec![x_plus_y()]);
        // Second and third defs recompute the already-available expr.
        let rows: Vec<usize> = results[0].recomputed.iter().map(|r| r.row).collect();
        assert_eq!(rows, vec![1, 2]);
    }

    /// A read-only statement carrying one recorded expression use.
    fn expr_use_stmt(e: Expr, row: usize) -> Statement {
        Statement {
            uses: vec![],
            defs: vec![],
            expr_uses: vec![ExprUse {
                expr: e,
                pos: pos(row),
            }],

            ..Default::default()
        }
    }

    /// Recorded expression uses report per-site availability: a use
    /// after the expression became available (and before its operands
    /// were redefined) is a reuse; a use after a kill is a
    /// recomputation site.
    #[test]
    fn avail_exprs_reports_use_site_availability() {
        // 0: a = x + y ; use(x + y) ; x = 1 ; use(x + y)
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![expr_def(1, "a", 0, x_plus_y())]),
                    expr_use_stmt(x_plus_y(), 1),
                    stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            2,
                            Some(DefValue::Const(ConstValue::Int(1))),
                        )],
                    ),
                    expr_use_stmt(x_plus_y(), 3),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        let uses = &results[0].expr_uses;
        assert_eq!(uses.len(), 2);
        assert!(uses[0].available);
        assert_eq!(uses[0].row, 1);
        assert!(!uses[1].available);
        assert_eq!(uses[1].row, 3);
    }

    /// Constants, bare variables, and unsummarized defs are ignored.
    #[test]
    fn avail_exprs_ignores_trivial_values() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "a",
                            0,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    ),
                    stmt(
                        vec![],
                        vec![def_val(2, "b", 1, Some(DefValue::Var("a".to_string())))],
                    ),
                    stmt(vec![], vec![def(3, "c", 2)]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = available_expressions(&func);
        assert!(results[0].available_in.is_empty());
        assert!(results[0].available_out.is_empty());
        assert!(results[0].recomputed.is_empty());
    }

    /// A defined-but-never-read variable is reported; used variables
    /// and parameters that are read are not.
    #[test]
    fn unused_variables_flags_never_read_bindings() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    // Parameters (entry defs): `used` is read later,
                    // `unused_param` never is.
                    stmt(vec![], vec![def(1, "used", 0), def(2, "unused_param", 0)]),
                    stmt(
                        vec![],
                        vec![
                            def(3, "dead_local", 1),
                            def(5, "_ignored", 1),
                            def(6, "_", 1),
                            def(7, "self", 1),
                        ],
                    ),
                    stmt(vec![use_("used", 2), use_("dead_local_later", 2)], vec![]),
                    stmt(vec![], vec![def(4, "dead_local_later", 3)]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = unused_variables(&func);
        let vars: Vec<&str> = results.iter().map(|u| u.variable.as_str()).collect();
        assert_eq!(vars, vec!["unused_param", "dead_local"]);
        assert!(results.iter().all(|u| u.function == "f"));
    }

    /// A variable used on any path counts as used even when some
    /// definitions of it are dead stores.
    #[test]
    fn unused_variables_counts_any_use() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![], vec![def(2, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(unused_variables(&func).is_empty());
        // Same name used in a *different* function does not count.
        let other = FunctionGraph {
            name: "g".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert_eq!(unused_variables(&other).len(), 0);
        let lonely = FunctionGraph {
            name: "h".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert_eq!(unused_variables(&lonely).len(), 1);
    }

    /// Blocks unreachable from entry are reported; reachable blocks
    /// (including loop bodies reached via back edges) are not.
    #[test]
    fn unreachable_blocks_flags_orphaned_blocks() {
        // 0 -> 1 -> 3; block 2 has no predecessors (dead branch).
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(1, "dead", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = unreachable_blocks(&func);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].block, 2);
        assert_eq!(results[0].function, "f");
        assert_eq!(results[0].variables, vec!["dead".to_string()]);
    }

    /// Dead code lowered into orphan blocks reports the variables it
    /// touches, and `dead_stores`/`unused_variables` leave unreachable
    /// blocks to `unreachable_blocks`.
    #[test]
    fn unreachable_orphan_block_variables_and_analysis_scope() {
        // 0 (entry, `return`) -> nothing; block 1 is dead fallthrough.
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![Statement {
                        returns: vec![ReturnValue {
                            expr: None,
                            unit: true,
                            pos: pos(0),
                        }],
                        ..Default::default()
                    }],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![
                        stmt(vec![], vec![def(1, "x", 1)]),
                        stmt(vec![use_("x", 2)], vec![]),
                    ],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = unreachable_blocks(&func);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].block, 1);
        assert_eq!(results[0].variables, vec!["x".to_string()]);
        // The dead `x` def/use pair is not a dead store or unused
        // variable — `unreachable_blocks` owns the finding.
        assert!(dead_stores(&func).is_empty());
        assert!(unused_variables(&func).is_empty());
    }

    /// Edges leaving unreachable blocks are fictitious: pruning keeps
    /// dead definitions out of live successors' reaching sets.
    #[test]
    fn prune_unreachable_edges_stops_dead_def_leak() {
        // Orphan block 1 defines `x` and edges into live block 2,
        // which uses `x` — without pruning the dead def would reach.
        let mut func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![2],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        prune_unreachable_edges(&mut func);
        assert!(func.blocks[1].successors.is_empty());
        assert_eq!(func.blocks[2].successors, Vec::<usize>::new());
        // Block 2's use of `x` now has no reaching definition.
        let reaching = reaching_definitions(&func);
        let r = reaching.iter().find(|r| r.use_pos.row == 1).unwrap();
        assert!(r.reaching.is_empty());
    }

    /// Empty structural blocks (e.g. unused loop-exit joins) are not
    /// reported even when unreachable.
    #[test]
    fn unreachable_blocks_ignores_empty_blocks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(unreachable_blocks(&func).is_empty());
    }

    /// An unreachable block containing even an inert statement (e.g. a
    /// lowered `return;`) is still dead code and is reported.
    #[test]
    fn unreachable_blocks_reports_inert_statement_blocks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = unreachable_blocks(&func);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].block, 1);
    }

    /// A fully connected CFG (incl. a loop back-edge) has no
    /// unreachable blocks.
    #[test]
    fn unreachable_blocks_empty_when_all_reachable() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                // Loop: 3 branches back to 1.
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![1, 4],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(unreachable_blocks(&func).is_empty());
    }

    /// A use before any definition of a local variable is a definite
    /// uninitialized use.
    #[test]
    fn uninitialized_uses_flags_definite_use_before_def() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![use_("x", 0)], vec![]),
                    stmt(vec![], vec![def(1, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = uninitialized_uses(&func);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].variable, "x");
        assert_eq!(results[0].use_pos.row, 0);
        assert!(results[0].definite);
    }

    /// A variable defined before the use on every path is not
    /// reported.
    #[test]
    fn uninitialized_uses_clean_when_defined_first() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(uninitialized_uses(&func).is_empty());
    }

    /// `int x;`-style declarations bind without assigning: a use
    /// after the declaration with no intervening assignment is a
    /// *definite* uninitialized use (the declaration contributes no
    /// reaching definition).
    #[test]
    fn uninitialized_uses_flags_use_after_bare_declaration() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![udef(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = uninitialized_uses(&func);
        assert_eq!(results.len(), 1, "results: {results:?}");
        assert_eq!(results[0].variable, "x");
        assert!(results[0].definite);
    }

    /// Declaration then assignment on one arm only: the join use is
    /// a *possible* uninitialized use.
    #[test]
    fn uninitialized_uses_decl_assign_on_one_arm_is_possible() {
        // 0 (decl) -> 1; 1 -> 2 (assign) and 3 (use); 2 -> 3.
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![udef(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(2, "x", 2)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = uninitialized_uses(&func);
        assert_eq!(results.len(), 1, "results: {results:?}");
        assert!(!results[0].definite);
    }

    /// A later real assignment clears the uninitialized state: no
    /// report.
    #[test]
    fn uninitialized_uses_decl_then_assign_is_clean() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![udef(1, "x", 0)]),
                    stmt(vec![], vec![def(2, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(uninitialized_uses(&func).is_empty());
    }

    /// A variable defined on only one arm of a diamond is a possible
    /// (not definite) uninitialized use at the join — some definition
    /// may reach, but not on every path.
    #[test]
    fn uninitialized_uses_flags_possible_use_at_join() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def(1, "x", 1)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = uninitialized_uses(&func);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].variable, "x");
        assert!(!results[0].definite);
    }

    /// Uses of names with no definition anywhere in the graph
    /// (globals, imports, `this`/`super` roots, captured outer
    /// names) are not local bindings and are never reported.
    #[test]
    fn uninitialized_uses_ignores_non_local_names() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![use_("g", 0), use_("this", 0)], vec![]),
                    stmt(vec![], vec![def(1, "x", 1)]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(uninitialized_uses(&func).is_empty());
    }

    /// Uses inside unreachable blocks are not reported even when no
    /// definition reaches them.
    #[test]
    fn uninitialized_uses_ignores_unreachable_blocks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![def(1, "x", 0)])],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        assert!(uninitialized_uses(&func).is_empty());
    }

    /// A loop-carried use sees the back-edge definition: `x` used at
    /// the loop head is not reported because the body defines it on
    /// every iteration after the first — but the first-iteration path
    /// still lacks a definition, so the use is a *possible*
    /// uninitialized use.
    #[test]
    fn uninitialized_uses_loop_head_is_possible() {
        // 0 -> 1 (head); 1 -> 2 (body), 3 (exit); 2 -> 1; 3 uses x.
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def(1, "x", 2)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),

            ..Default::default()
        };
        let results = uninitialized_uses(&func);
        // Head use: possible (first iteration has no def). Exit use:
        // also possible (zero-iteration path skips the body def).
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| !r.definite));
        assert!(results.iter().all(|r| r.variable == "x"));
    }

    /// A guard that evaluates to `false` under constant propagation
    /// marks its edge dead; the sibling edge (negated guard) and
    /// unknown guards stay live.
    #[test]
    fn branch_pruning_reports_only_statically_false_guards() {
        use crate::dataflow::{BinOp, BranchGuard, Expr};
        // 0 defines flag = false and n = 1, then branches to 1/2 on
        // `flag`; 2 -> 3 on `n == 2` (unknown -> wait, n is const 1,
        // so `n == 2` is false too). 1 -> 3 unguarded.
        let eq = |l: Expr, r: Expr| Expr::Binary {
            op: BinOp::Eq,
            lhs: Box::new(l),
            rhs: Box::new(r),
        };
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(
                        vec![],
                        vec![
                            def_val(1, "flag", 0, Some(DefValue::Const(ConstValue::Bool(false)))),
                            def_val(2, "n", 0, Some(DefValue::Const(ConstValue::Int(1)))),
                        ],
                    )],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: vec![
                // flag == false -> dead
                BranchGuard {
                    from: 0,
                    to: 1,
                    guard: Expr::Var("flag".into()),
                },
                // !flag == true -> live
                BranchGuard {
                    from: 0,
                    to: 2,
                    guard: Expr::Unary {
                        op: UnOp::Not,
                        expr: Box::new(Expr::Var("flag".into())),
                    },
                },
                // n == 2 -> false (n is 1) -> dead
                BranchGuard {
                    from: 2,
                    to: 3,
                    guard: eq(Expr::Var("n".into()), Expr::Const(ConstValue::Int(2))),
                },
            ],
            ..Default::default()
        };
        let dead = branch_pruning(&func);
        assert_eq!(dead.len(), 2);
        assert!(dead.iter().any(|d| d.from == 0 && d.to == 1));
        assert!(dead.iter().any(|d| d.from == 2 && d.to == 3));
    }

    /// Guards on unreachable source blocks are ignored, and graphs
    /// without recorded branches produce no results.
    #[test]
    fn branch_pruning_ignores_unreachable_and_unannotated() {
        use crate::dataflow::{BranchGuard, Expr};
        // Block 1 is unreachable; its false guard must not be
        // reported.
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Bool(false))),
                        )],
                    )],
                    successors: vec![],
                },
            ],
            branches: vec![BranchGuard {
                from: 1,
                to: 0,
                guard: Expr::Var("x".into()),
            }],
            ..Default::default()
        };
        assert!(branch_pruning(&func).is_empty());
        // No branches recorded at all.
        let bare = FunctionGraph {
            branches: Vec::new(),
            ..func
        };
        assert!(branch_pruning(&bare).is_empty());
    }

    // ----- interval analysis (abstract interpretation) -----

    /// `if (c) { x = 0 } else { x = 10 }; use x` — the join gives
    /// `x ∈ [0, 10]`.
    #[test]
    fn interval_analysis_reports_join_ranges() {
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def_val(2, "x", 0, int(10))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 4)], vec![])],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].variable, "x");
        assert_eq!(facts[0].lo, Some(0));
        assert_eq!(facts[0].hi, Some(10));
    }

    /// `i = 0; while (i < n) { use i; i = i + 1 }` — widening gives
    /// `i ∈ [0, ∞)` at the loop header.
    #[test]
    fn interval_analysis_widens_loop_bounds() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "i",
                            0,
                            Some(DefValue::Const(ConstValue::Int(0))),
                        )],
                    )],
                    successors: vec![1],
                },
                // Header: use i, exit to 3.
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("i", 1)], vec![])],
                    successors: vec![2, 3],
                },
                // Body: i = i + 1, back to header.
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![expr_def(
                            2,
                            "i",
                            1,
                            Expr::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(Expr::Var("i".to_string())),
                                rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                            },
                        )],
                    )],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: Vec::new(),
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        // Header use and body-entry use both see `i ∈ [0, ∞)`.
        let header = facts
            .iter()
            .find(|f| f.use_pos.row == 1 && f.variable == "i")
            .expect("expected interval fact for i");
        assert_eq!(header.lo, Some(0));
        assert_eq!(header.hi, None);
    }

    /// `x ∈ [0, 3]` (join of two constants) makes the guard `x > 5`
    /// statically false even though constant propagation cannot
    /// decide it — the interval fallback prunes the edge.
    #[test]
    fn branch_pruning_uses_intervals_when_constants_fail() {
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def_val(2, "x", 0, int(3))])],
                    successors: vec![3],
                },
                // Decision block: `if (x > 5)` — always false.
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4, 5],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 5,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: vec![
                BranchGuard {
                    from: 3,
                    to: 4,
                    guard: Expr::Binary {
                        op: BinOp::Gt,
                        lhs: Box::new(Expr::Var("x".to_string())),
                        rhs: Box::new(Expr::Const(ConstValue::Int(5))),
                    },
                },
                BranchGuard {
                    from: 3,
                    to: 5,
                    guard: Expr::Unary {
                        op: UnOp::Not,
                        expr: Box::new(Expr::Binary {
                            op: BinOp::Gt,
                            lhs: Box::new(Expr::Var("x".to_string())),
                            rhs: Box::new(Expr::Const(ConstValue::Int(5))),
                        }),
                    },
                },
            ],
            ..Default::default()
        };
        // Constant propagation cannot decide `x > 5` (x is not a
        // single constant); the interval fallback must prune 3 -> 4.
        let dead = branch_pruning(&func);
        assert_eq!(dead.len(), 1);
        assert_eq!(dead[0].from, 3);
        assert_eq!(dead[0].to, 4);
    }

    /// Guarded edges refine the interval environment flowing along
    /// them: `x ∈ [0, 10]` becomes `x ∈ [6, 10]` on the `x > 5` true
    /// edge and `x ∈ [0, 5]` on the false edge.
    #[test]
    fn interval_analysis_refines_guarded_edges() {
        let gt5 = || Expr::Binary {
            op: BinOp::Gt,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Const(ConstValue::Int(5))),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def_val(2, "x", 0, int(10))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4, 5],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![stmt(vec![use_("x", 4)], vec![])],
                    successors: vec![],
                },
                BasicBlock {
                    id: 5,
                    statements: vec![stmt(vec![use_("x", 5)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![
                BranchGuard {
                    from: 3,
                    to: 4,
                    guard: gt5(),
                },
                BranchGuard {
                    from: 3,
                    to: 5,
                    guard: Expr::Unary {
                        op: UnOp::Not,
                        expr: Box::new(gt5()),
                    },
                },
            ],
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        assert_eq!(facts.len(), 2);
        let true_edge = facts.iter().find(|f| f.use_pos.row == 4).unwrap();
        assert_eq!((true_edge.lo, true_edge.hi), (Some(6), Some(10)));
        let false_edge = facts.iter().find(|f| f.use_pos.row == 5).unwrap();
        assert_eq!((false_edge.lo, false_edge.hi), (Some(0), Some(5)));
    }

    /// `x < n` with `n` a non-constant interval refines `x`'s upper
    /// bound from `n`'s upper bound (`x ≤ n.hi - 1`), and the negated
    /// edge `x >= n` raises `x`'s lower bound from `n`'s lower bound.
    #[test]
    fn interval_analysis_refines_var_cmp_expr_guards() {
        let lt = || Expr::Binary {
            op: BinOp::Lt,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Var("n".to_string())),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(1, "x", 0, int(0)), def_val(2, "n", 0, int(3))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(3, "x", 0, int(10)), def_val(4, "n", 0, int(5))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4, 5],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![stmt(vec![use_("x", 4)], vec![])],
                    successors: vec![],
                },
                BasicBlock {
                    id: 5,
                    statements: vec![stmt(vec![use_("x", 5)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![
                BranchGuard {
                    from: 3,
                    to: 4,
                    guard: lt(),
                },
                BranchGuard {
                    from: 3,
                    to: 5,
                    guard: Expr::Unary {
                        op: UnOp::Not,
                        expr: Box::new(lt()),
                    },
                },
            ],
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        // `x < n` under `x ∈ [0,10]`, `n ∈ [3,5]`: `x ≤ 5 - 1 = 4`.
        let true_edge = facts.iter().find(|f| f.use_pos.row == 4).unwrap();
        assert_eq!((true_edge.lo, true_edge.hi), (Some(0), Some(4)));
        // `!(x < n)` ⇒ `x >= n`: `x ≥ 3`.
        let false_edge = facts.iter().find(|f| f.use_pos.row == 5).unwrap();
        assert_eq!((false_edge.lo, false_edge.hi), (Some(3), Some(10)));
    }

    /// `i < j` refines both variables: `i ≤ j.hi - 1` and
    /// `j ≥ i.lo + 1`, each against the pre-refinement environment.
    #[test]
    fn interval_analysis_refines_var_cmp_var_guards() {
        let lt = || Expr::Binary {
            op: BinOp::Lt,
            lhs: Box::new(Expr::Var("i".to_string())),
            rhs: Box::new(Expr::Var("j".to_string())),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(1, "i", 0, int(0)), def_val(2, "j", 0, int(0))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(3, "i", 0, int(10)), def_val(4, "j", 0, int(8))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![stmt(vec![use_("i", 4), use_("j", 4)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![BranchGuard {
                from: 3,
                to: 4,
                guard: lt(),
            }],
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        // `i < j` under `i ∈ [0,10]`, `j ∈ [0,8]`: `i ≤ 7`, `j ≥ 1`.
        let i_fact = facts.iter().find(|f| f.variable == "i").unwrap();
        assert_eq!((i_fact.lo, i_fact.hi), (Some(0), Some(7)));
        let j_fact = facts.iter().find(|f| f.variable == "j").unwrap();
        assert_eq!((j_fact.lo, j_fact.hi), (Some(1), Some(8)));
    }

    /// `x == n + 1` confines `x` to the compound operand's interval
    /// (`n ∈ [3,5]` ⇒ `n + 1 ∈ [4,6]` ⇒ `x ∈ [4,6]`).
    #[test]
    fn interval_analysis_refines_eq_compound_guard() {
        let eq = || Expr::Binary {
            op: BinOp::Eq,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(Expr::Var("n".to_string())),
                rhs: Box::new(Expr::Const(ConstValue::Int(1))),
            }),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(1, "x", 0, int(0)), def_val(2, "n", 0, int(3))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(3, "x", 0, int(10)), def_val(4, "n", 0, int(5))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![stmt(vec![use_("x", 4)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![BranchGuard {
                from: 3,
                to: 4,
                guard: eq(),
            }],
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        let fact = facts.iter().find(|f| f.variable == "x").unwrap();
        assert_eq!((fact.lo, fact.hi), (Some(4), Some(6)));
    }

    /// Inside the `x > 5` true branch `x ∈ [6, 10]`, so a repeated
    /// `x > 5` guard is statically true and its false edge prunes.
    #[test]
    fn branch_pruning_uses_refined_intervals() {
        let gt5 = || Expr::Binary {
            op: BinOp::Gt,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Const(ConstValue::Int(5))),
        };
        let not_gt5 = || Expr::Unary {
            op: UnOp::Not,
            expr: Box::new(gt5()),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def_val(2, "x", 0, int(10))])],
                    successors: vec![3],
                },
                // Outer decision: `if (x > 5)`.
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4, 5],
                },
                // Inner decision inside the true branch: `x > 5` again.
                BasicBlock {
                    id: 4,
                    statements: vec![],
                    successors: vec![6, 7],
                },
                BasicBlock {
                    id: 5,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 6,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 7,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: vec![
                BranchGuard {
                    from: 3,
                    to: 4,
                    guard: gt5(),
                },
                BranchGuard {
                    from: 3,
                    to: 5,
                    guard: not_gt5(),
                },
                BranchGuard {
                    from: 4,
                    to: 6,
                    guard: gt5(),
                },
                BranchGuard {
                    from: 4,
                    to: 7,
                    guard: not_gt5(),
                },
            ],
            ..Default::default()
        };
        let dead = branch_pruning(&func);
        // Only the inner false edge (4 -> 7) is dead: `x ∈ [6, 10]`
        // there makes `!(x > 5)` evaluate to `{0}`.
        assert_eq!(dead.len(), 1);
        assert_eq!((dead[0].from, dead[0].to), (4, 7));
    }

    /// A disjunction's true edge joins the refinements of its sides:
    /// `x > 5 || x > 3` under `x ∈ [0, 10]` keeps the hull
    /// `[4, 10]`, and the false edge `!(a || b)` refines both sides
    /// to `x ∈ [0, 3]`.
    #[test]
    fn interval_analysis_refines_disjunctive_guards() {
        let gt = |k: i64| Expr::Binary {
            op: BinOp::Gt,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Const(ConstValue::Int(k))),
        };
        let or = Expr::Binary {
            op: BinOp::Or,
            lhs: Box::new(gt(5)),
            rhs: Box::new(gt(3)),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def_val(2, "x", 0, int(10))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4, 5],
                },
                BasicBlock {
                    id: 4,
                    statements: vec![stmt(vec![use_("x", 4)], vec![])],
                    successors: vec![],
                },
                BasicBlock {
                    id: 5,
                    statements: vec![stmt(vec![use_("x", 5)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![
                BranchGuard {
                    from: 3,
                    to: 4,
                    guard: or.clone(),
                },
                BranchGuard {
                    from: 3,
                    to: 5,
                    guard: Expr::Unary {
                        op: UnOp::Not,
                        expr: Box::new(or),
                    },
                },
            ],
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        let true_edge = facts.iter().find(|f| f.use_pos.row == 4).unwrap();
        assert_eq!((true_edge.lo, true_edge.hi), (Some(4), Some(10)));
        let false_edge = facts.iter().find(|f| f.use_pos.row == 5).unwrap();
        assert_eq!((false_edge.lo, false_edge.hi), (Some(0), Some(3)));
    }

    /// Inside the `x > 5 || x > 3` true branch the disjunctive
    /// refinement leaves `x ∈ [4, 10]`, so a nested `x < 4` guard is
    /// statically false — constant propagation alone cannot decide
    /// either guard.
    #[test]
    fn branch_pruning_uses_disjunctive_refinement() {
        let gt = |k: i64| Expr::Binary {
            op: BinOp::Gt,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Const(ConstValue::Int(k))),
        };
        let lt = |k: i64| Expr::Binary {
            op: BinOp::Lt,
            lhs: Box::new(Expr::Var("x".to_string())),
            rhs: Box::new(Expr::Const(ConstValue::Int(k))),
        };
        let not = |e: Expr| Expr::Unary {
            op: UnOp::Not,
            expr: Box::new(e),
        };
        let or = Expr::Binary {
            op: BinOp::Or,
            lhs: Box::new(gt(5)),
            rhs: Box::new(gt(3)),
        };
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![def_val(2, "x", 0, int(10))])],
                    successors: vec![3],
                },
                // Outer decision: `if (x > 5 || x > 3)`.
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![4, 5],
                },
                // Inner decision inside the true branch: `if (x < 4)`.
                BasicBlock {
                    id: 4,
                    statements: vec![],
                    successors: vec![6, 7],
                },
                BasicBlock {
                    id: 5,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 6,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 7,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            branches: vec![
                BranchGuard {
                    from: 3,
                    to: 4,
                    guard: or.clone(),
                },
                BranchGuard {
                    from: 3,
                    to: 5,
                    guard: not(or.clone()),
                },
                BranchGuard {
                    from: 4,
                    to: 6,
                    guard: lt(4),
                },
                BranchGuard {
                    from: 4,
                    to: 7,
                    guard: not(lt(4)),
                },
            ],
            ..Default::default()
        };
        let dead = branch_pruning(&func);
        // Only the inner true edge (4 -> 6) is dead: the disjunctive
        // refinement leaves `x ∈ [4, 10]` there, so `x < 4` is `{0}`.
        assert_eq!(dead.len(), 1);
        assert_eq!((dead[0].from, dead[0].to), (4, 6));
    }

    /// Acyclic joins must not widen: the join block (id 2) is
    /// numbered *before* one of its predecessors (id 3), so the
    /// first fixpoint sweep sees only `[0, 0]`; when `[10, 10]`
    /// arrives the bound "grows" — but this is not a loop, so the
    /// result is the exact `[0, 10]`, not `[0, +inf)`.
    #[test]
    fn interval_analysis_acyclic_join_does_not_widen() {
        let int = |i: i64| Some(DefValue::Const(ConstValue::Int(i)));
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 3],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, int(0))])],
                    successors: vec![2],
                },
                // Join numbered before predecessor 3.
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![use_("x", 2)], vec![])],
                    successors: vec![],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![], vec![def_val(3, "x", 0, int(10))])],
                    successors: vec![2],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        let facts = interval_analysis(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!((facts[0].lo, facts[0].hi), (Some(0), Some(10)));
    }

    // ----- taint analysis (documented-subset source-to-sink) -----

    /// `x = <unmodeled>; y = x + 1; use y` — both the `x` read in the
    /// RHS and the `y` read are tainted by `x`'s definition.
    #[test]
    fn taint_analysis_reports_unmodeled_sources() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def_val(1, "x", 0, None)]),
                    stmt(
                        vec![use_("x", 1)],
                        vec![def_val(
                            2,
                            "y",
                            1,
                            Some(DefValue::Expr(Expr::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(Expr::Var("x".into())),
                                rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                            })),
                        )],
                    ),
                    stmt(vec![use_("y", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let tainted = taint_analysis(&func);
        assert_eq!(tainted.len(), 2);
        // x's use inside `x + 1` is tainted by x's own definition.
        assert_eq!(tainted[0].variable, "x");
        assert_eq!(tainted[0].sources.len(), 1);
        assert_eq!(tainted[0].sources[0].def_id, 1);
        assert_eq!(tainted[0].sources[0].variable, "x");
        // y's use inherits x's source through the Expr def.
        assert_eq!(tainted[1].variable, "y");
        assert_eq!(tainted[1].sources.len(), 1);
        assert_eq!(tainted[1].sources[0].def_id, 1);
        assert!(!tainted[1].truncated);
    }

    /// `x = <unmodeled>; x = 5; use x` — the constant definition
    /// kills the taint, so nothing is reported.
    #[test]
    fn taint_analysis_constant_kills_sources() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def_val(1, "x", 0, None)]),
                    stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            1,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    ),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(taint_analysis(&func).is_empty());
    }

    /// `if (c) { x = <unmodeled> } else { x = 5 }; use x` — the join
    /// keeps the tainted path's source.
    #[test]
    fn taint_analysis_joins_branch_sources() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![def_val(1, "x", 0, None)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        let tainted = taint_analysis(&func);
        assert_eq!(tainted.len(), 1);
        assert_eq!(tainted[0].variable, "x");
        assert_eq!(tainted[0].sources.len(), 1);
        assert_eq!(tainted[0].sources[0].def_id, 1);
    }

    /// `x = <unmodeled>; y = x; use y` — a `Var` copy propagates the
    /// source without adding a new one.
    #[test]
    fn taint_analysis_var_copy_propagates() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def_val(1, "x", 0, None)]),
                    stmt(
                        vec![],
                        vec![def_val(2, "y", 1, Some(DefValue::Var("x".into())))],
                    ),
                    stmt(vec![use_("y", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let tainted = taint_analysis(&func);
        assert_eq!(tainted.len(), 1);
        assert_eq!(tainted[0].variable, "y");
        assert_eq!(tainted[0].sources.len(), 1);
        assert_eq!(tainted[0].sources[0].def_id, 1);
    }

    /// `x = <unmodeled>; exec(x)` — the tainted use feeding a call
    /// argument records the callee as `call_context` (sink
    /// attribution, 2D/D6).
    #[test]
    fn taint_analysis_attributes_call_sinks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def_val(1, "x", 0, None)]),
                    Statement {
                        uses: vec![use_("x", 1)],
                        calls: vec![CallRecord {
                            callee: "exec".to_string(),
                            method: false,
                            receiver: None,
                            args: vec![Some(Expr::Var("x".into()))],
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let tainted = taint_analysis(&func);
        assert_eq!(tainted.len(), 1);
        assert_eq!(tainted[0].variable, "x");
        assert_eq!(tainted[0].call_context, vec!["exec".to_string()]);
    }

    /// A tainted use that does not feed a call argument keeps an
    /// empty `call_context`.
    #[test]
    fn taint_analysis_non_call_use_has_no_context() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![def_val(1, "x", 0, None)]),
                    Statement {
                        uses: vec![use_("x", 1), use_("x", 1)],
                        calls: vec![CallRecord {
                            callee: "exec".to_string(),
                            method: false,
                            receiver: None,
                            args: vec![Some(Expr::Var("other".into()))],
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let tainted = taint_analysis(&func);
        assert_eq!(tainted.len(), 1);
        assert!(tainted[0].call_context.is_empty());
    }

    // ---- null analysis (2D/D6 item 4) ----

    fn null_def(id: usize, var: &str, row: usize) -> Definition {
        def_val(id, var, row, Some(DefValue::Const(ConstValue::Null)))
    }

    /// `x = null; use x` — the null literal binds and the use is
    /// reported.
    #[test]
    fn null_analysis_reports_definitely_null_use() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
        assert_eq!(uses[0].use_pos.row, 1);
        assert!(uses[0].call_context.is_empty());
    }

    /// `x = null; y = x; use y` — a `Var` copy inherits nullness.
    #[test]
    fn null_analysis_var_copy_propagates() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    stmt(
                        vec![],
                        vec![def_val(2, "y", 1, Some(DefValue::Var("x".into())))],
                    ),
                    stmt(vec![use_("y", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "y");
    }

    /// `x = null; x = 5; use x` — the constant definition kills
    /// nullness, so nothing is reported.
    #[test]
    fn null_analysis_constant_kills_nullness() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            1,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    ),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(null_analysis(&func).is_empty());
    }

    /// `if (c) { x = null } else { x = 5 }; use x` — the join
    /// intersects: null on only one path is not reported. When both
    /// branches bind null the use is reported.
    #[test]
    fn null_analysis_join_requires_all_paths() {
        let build = |else_const: ConstValue| FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![null_def(1, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(2, "x", 0, Some(DefValue::Const(else_const)))],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        assert!(null_analysis(&build(ConstValue::Int(5))).is_empty());
        let both_null = null_analysis(&build(ConstValue::Null));
        assert_eq!(both_null.len(), 1);
        assert_eq!(both_null[0].variable, "x");
    }

    /// A null use feeding a recorded call's argument carries the
    /// callee as `call_context`.
    #[test]
    fn null_analysis_attributes_call_sinks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    Statement {
                        uses: vec![use_("x", 1)],
                        calls: vec![CallRecord {
                            callee: "consume".to_string(),
                            method: false,
                            receiver: None,
                            args: vec![Some(Expr::Var("x".into()))],
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].call_context, vec!["consume".to_string()]);
    }

    /// A use inside an `ExprUse` tree reports once per variable at
    /// the expression's position.
    #[test]
    fn null_analysis_reports_expr_use_vars() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    Statement {
                        expr_uses: vec![ExprUse {
                            expr: Expr::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(Expr::Var("x".into())),
                                rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                            },
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
        assert_eq!(uses[0].use_pos.row, 1);
    }

    /// Uses in blocks unreachable from the entry are not reported —
    /// their boundary env is the universe, not a real fixpoint.
    #[test]
    fn null_analysis_skips_unreachable_blocks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![
                        stmt(vec![], vec![null_def(1, "x", 0)]),
                        stmt(vec![use_("x", 1)], vec![]),
                    ],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        assert!(null_analysis(&func).is_empty());
    }

    // ---- maybe-null analysis (X11 first slice) ----

    /// `if (c) { x = null } else { x = 5 }; use x` — the join case
    /// `null_analysis` discards: null reaches on one path only, so the
    /// use is maybe-null.
    #[test]
    fn maybe_null_reports_join_discarded_cases() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![null_def(1, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        assert!(null_analysis(&func).is_empty());
        let uses = maybe_null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
        assert_eq!(uses[0].use_pos.row, 3);
    }

    /// `x = null; use x` — definitely-null on every path, so the
    /// maybe-null analysis excludes it (the two analyses partition
    /// the finding space).
    #[test]
    fn maybe_null_excludes_definitely_null_uses() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert_eq!(null_analysis(&func).len(), 1);
        assert!(maybe_null_analysis(&func).is_empty());
    }

    /// `x = null; x = 5; use x` — a provable non-nullish rebind kills
    /// maybe-nullness just like definite nullness.
    #[test]
    fn maybe_null_killed_by_non_nullish_rebind() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![null_def(1, "x", 0)]),
                    stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            1,
                            Some(DefValue::Const(ConstValue::Int(5))),
                        )],
                    ),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(maybe_null_analysis(&func).is_empty());
    }

    /// `x = undefined` (JS/TS `ConstValue::Undefined`) is null-ish for
    /// the maybe-null lattice too.
    #[test]
    fn maybe_null_treats_undefined_as_nullish() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Undefined)),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Int(1))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        let uses = maybe_null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
    }

    /// `x = null` on one path, `y = x` copy, `use y` — maybe-nullness
    /// propagates through `Var` copies like definite nullness.
    #[test]
    fn maybe_null_var_copy_propagates() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![null_def(1, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(
                        vec![],
                        vec![def_val(
                            2,
                            "x",
                            0,
                            Some(DefValue::Const(ConstValue::Int(0))),
                        )],
                    )],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![
                        stmt(
                            vec![],
                            vec![def_val(3, "y", 3, Some(DefValue::Var("x".into())))],
                        ),
                        stmt(vec![use_("y", 4)], vec![]),
                    ],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        let uses = maybe_null_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "y");
    }

    /// `x = null` under `if (false)` — guard pruning records the
    /// branch's block as dead via `guard_is_false(Null)`, so the use
    /// inside it is not reported.
    #[test]
    fn null_is_falsy_for_guard_pruning() {
        assert!(guard_is_false(&ConstValue::Null));
        assert!(!guard_is_false(&ConstValue::Str("s".into())));
    }

    // ---- option-none analysis (capability X12 first slice) ----

    fn none_def(id: usize, var: &str, row: usize) -> Definition {
        def_val(
            id,
            var,
            row,
            Some(DefValue::Variant(VariantValue {
                enum_: "Option".to_string(),
                variant: "None".to_string(),
            })),
        )
    }

    fn some_def(id: usize, var: &str, row: usize) -> Definition {
        def_val(
            id,
            var,
            row,
            Some(DefValue::Variant(VariantValue {
                enum_: "Option".to_string(),
                variant: "Some".to_string(),
            })),
        )
    }

    fn err_def(id: usize, var: &str, row: usize) -> Definition {
        def_val(
            id,
            var,
            row,
            Some(DefValue::Variant(VariantValue {
                enum_: "Result".to_string(),
                variant: "Err".to_string(),
            })),
        )
    }

    fn ok_def(id: usize, var: &str, row: usize) -> Definition {
        def_val(
            id,
            var,
            row,
            Some(DefValue::Variant(VariantValue {
                enum_: "Result".to_string(),
                variant: "Ok".to_string(),
            })),
        )
    }

    /// `x = None; use x` — the variant binding is reported by the
    /// must-analysis.
    #[test]
    fn option_none_reports_definitely_none_use() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![none_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = option_none_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
        assert_eq!(uses[0].use_pos.row, 1);
        assert!(uses[0].call_context.is_empty());
    }

    /// `x = None; y = x; use y` — a `Var` copy inherits none-ness.
    #[test]
    fn option_none_var_copy_propagates() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![none_def(1, "x", 0)]),
                    stmt(
                        vec![],
                        vec![def_val(2, "y", 1, Some(DefValue::Var("x".into())))],
                    ),
                    stmt(vec![use_("y", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = option_none_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "y");
    }

    /// `x = None; x = Some(_); use x` — the `Some` binding kills
    /// none-ness; unmodeled RHS (calls/params) kills it too.
    #[test]
    fn option_none_killed_by_some_and_unmodeled() {
        let build = |second: Definition| FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![none_def(1, "x", 0)]),
                    stmt(vec![], vec![second]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(option_none_analysis(&build(some_def(2, "x", 1))).is_empty());
        assert!(option_none_analysis(&build(def_val(2, "x", 1, None))).is_empty());
        assert!(maybe_option_none_analysis(&build(some_def(2, "x", 1))).is_empty());
    }

    /// Non-`Option` variant constructors (`Result::Err`) do not seed
    /// or preserve none-ness.
    #[test]
    fn option_none_ignores_other_enums() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(
                        vec![],
                        vec![def_val(
                            1,
                            "x",
                            0,
                            Some(DefValue::Variant(VariantValue {
                                enum_: "Result".to_string(),
                                variant: "Err".to_string(),
                            })),
                        )],
                    ),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(option_none_analysis(&func).is_empty());
        assert!(maybe_option_none_analysis(&func).is_empty());
    }

    /// `if (c) { x = None } else { x = Some(_) }; use x` — the must
    /// join discards the finding; the may-analysis reports it, and
    /// the two result sets stay disjoint.
    #[test]
    fn option_none_maybe_reports_join_case() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![none_def(1, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![some_def(2, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        assert!(option_none_analysis(&func).is_empty());
        let maybe = maybe_option_none_analysis(&func);
        assert_eq!(maybe.len(), 1);
        assert_eq!(maybe[0].variable, "x");
    }

    /// Both branches binding `None` makes the use definitely-`None`;
    /// the may-analysis excludes it (disjoint partition).
    #[test]
    fn option_none_both_branches_none_is_definite() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![none_def(1, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![none_def(2, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        assert_eq!(option_none_analysis(&func).len(), 1);
        assert!(maybe_option_none_analysis(&func).is_empty());
    }

    /// A `None` use feeding a recorded call's receiver carries the
    /// callee as `call_context` (the `.unwrap()` sink shape).
    #[test]
    fn option_none_attributes_call_sinks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![none_def(1, "x", 0)]),
                    Statement {
                        uses: vec![use_("x", 1)],
                        calls: vec![CallRecord {
                            callee: "unwrap".to_string(),
                            method: true,
                            receiver: Some(Expr::Var("x".into())),
                            args: vec![],
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = option_none_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].call_context, vec!["unwrap".to_string()]);
    }

    // ---- result-err analysis (capability X12 Result slice) ----

    /// `x = Err(_); use x` — the must-analysis reports it.
    #[test]
    fn result_err_reports_definitely_err_use() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![err_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = result_err_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
        assert_eq!(uses[0].use_pos.row, 1);
        assert!(uses[0].call_context.is_empty());
        assert!(maybe_result_err_analysis(&func).is_empty());
    }

    /// `x = Err(_); y = x; use y` — a `Var` copy inherits err-ness.
    #[test]
    fn result_err_var_copy_propagates() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![err_def(1, "x", 0)]),
                    stmt(
                        vec![],
                        vec![def_val(2, "y", 1, Some(DefValue::Var("x".into())))],
                    ),
                    stmt(vec![use_("y", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = result_err_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "y");
    }

    /// `x = Err(_); x = Ok(_); use x` — `Ok` kills err-ness;
    /// unmodeled RHS (calls/params) kills it too.
    #[test]
    fn result_err_killed_by_ok_and_unmodeled() {
        let build = |second: Definition| FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![err_def(1, "x", 0)]),
                    stmt(vec![], vec![second]),
                    stmt(vec![use_("x", 2)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(result_err_analysis(&build(ok_def(2, "x", 1))).is_empty());
        assert!(result_err_analysis(&build(def_val(2, "x", 1, None))).is_empty());
        assert!(maybe_result_err_analysis(&build(ok_def(2, "x", 1))).is_empty());
    }

    /// Non-`Result` variant constructors (`Option::None`) do not seed
    /// or preserve err-ness.
    #[test]
    fn result_err_ignores_other_enums() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![none_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        assert!(result_err_analysis(&func).is_empty());
        assert!(maybe_result_err_analysis(&func).is_empty());
    }

    /// `if (c) { x = Err(_) } else { x = Ok(_) }; use x` — the must
    /// join discards the finding; the may-analysis reports it, and
    /// the two result sets stay disjoint.
    #[test]
    fn result_err_maybe_reports_join_case() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![err_def(1, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![], vec![ok_def(2, "x", 0)])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 3)], vec![])],
                    successors: vec![],
                },
            ],
            branches: vec![],
            ..Default::default()
        };
        assert!(result_err_analysis(&func).is_empty());
        let maybe = maybe_result_err_analysis(&func);
        assert_eq!(maybe.len(), 1);
        assert_eq!(maybe[0].variable, "x");
    }

    /// An `Err` use feeding a recorded call's receiver carries the
    /// callee as `call_context` (the `.unwrap()` sink shape).
    #[test]
    fn result_err_attributes_call_sinks() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(vec![], vec![err_def(1, "x", 0)]),
                    Statement {
                        uses: vec![use_("x", 1)],
                        calls: vec![CallRecord {
                            callee: "unwrap".to_string(),
                            method: true,
                            receiver: Some(Expr::Var("x".into())),
                            args: vec![],
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            branches: vec![],
            ..Default::default()
        };
        let uses = result_err_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].call_context, vec!["unwrap".to_string()]);
    }

    // ---- variant refinements (X12 `match`/`if let` narrowing) ----

    /// A `VariantRefinement` pinning `x` to `Option::None` at a block
    /// entry makes uses inside it definitely-`None` even though no
    /// definition binds `x` — the pattern match is the source.
    #[test]
    fn variant_refinement_pins_target_variant() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
            ],
            variant_refinements: vec![VariantRefinement {
                block: 1,
                variable: "x".to_string(),
                variant: VariantValue {
                    enum_: "Option".to_string(),
                    variant: "None".to_string(),
                },
            }],
            ..Default::default()
        };
        let uses = option_none_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].variable, "x");
        assert!(maybe_option_none_analysis(&func).is_empty());
    }

    /// A refinement pinning a *different* variant removes the
    /// variable from the environment: `x = None` upstream, then a
    /// `Some` arm refinement — the use inside is not reported.
    #[test]
    fn variant_refinement_other_variant_removes() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![none_def(1, "x", 0)])],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![],
                },
            ],
            variant_refinements: vec![VariantRefinement {
                block: 2,
                variable: "x".to_string(),
                variant: VariantValue {
                    enum_: "Option".to_string(),
                    variant: "Some".to_string(),
                },
            }],
            ..Default::default()
        };
        let uses = option_none_analysis(&func);
        // Block 1 still reports (x is None there); block 2's `Some`
        // refinement suppresses its use.
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].use_pos.row, 1);
    }

    /// Refinements are per-block: a sibling arm without one keeps the
    /// join environment (here: no variant knowledge → no reports).
    #[test]
    fn variant_refinement_scoped_to_its_block() {
        let func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![stmt(vec![use_("x", 1)], vec![])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            variant_refinements: vec![VariantRefinement {
                block: 1,
                variable: "x".to_string(),
                variant: VariantValue {
                    enum_: "Option".to_string(),
                    variant: "None".to_string(),
                },
            }],
            ..Default::default()
        };
        let uses = option_none_analysis(&func);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].use_pos.row, 1);
    }

    // ---- interprocedural constant summaries (2D/D4) ----

    fn call_stmt(callee: &str, args: Vec<Option<Expr>>) -> Statement {
        Statement {
            calls: vec![CallRecord {
                callee: callee.to_string(),
                method: false,
                receiver: None,
                args,
                pos: pos(0),
            }],
            ..Default::default()
        }
    }

    fn return_stmt(expr: Option<Expr>) -> Statement {
        Statement {
            returns: vec![ReturnValue {
                expr,
                unit: false,
                pos: pos(0),
            }],
            ..Default::default()
        }
    }

    /// A bare `return`/`return;` — a unit exit.
    fn unit_return_stmt() -> Statement {
        Statement {
            returns: vec![ReturnValue {
                expr: None,
                unit: true,
                pos: pos(0),
            }],
            ..Default::default()
        }
    }

    /// `fn callee(x) { x }` — one param, identity return.
    fn identity_callee() -> FunctionGraph {
        FunctionGraph {
            name: "callee".to_string(),
            entry: 0,
            params: vec!["x".to_string()],
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    stmt(
                        vec![],
                        vec![def_val(1, "x", 0, Some(DefValue::Var("x".to_string())))],
                    ),
                    return_stmt(Some(Expr::Var("x".to_string()))),
                ],
                successors: vec![],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn summaries_const_arg_flows_to_param_and_return() {
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![call_stmt(
                    "callee",
                    vec![Some(Expr::Const(ConstValue::Int(3)))],
                )],
                successors: vec![],
            }],
            ..Default::default()
        };
        let set = interprocedural_summaries(&[identity_callee(), caller]);
        assert_eq!(set.summaries.len(), 2);
        let callee = &set.summaries[0];
        assert_eq!(callee.function, "callee");
        assert_eq!(
            callee.params[0].cell,
            SummaryCell::Const(ConstValue::Int(3))
        );
        assert_eq!(callee.returns, SummaryCell::Const(ConstValue::Int(3)));
        assert_eq!(callee.call_sites, 1);
        assert_eq!(set.unresolved_calls, 0);
        assert_eq!(set.ambiguous_calls, 0);
    }

    #[test]
    fn summaries_variable_arg_poisons_param_and_return() {
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![call_stmt("callee", vec![Some(Expr::Var("y".to_string()))])],
                successors: vec![],
            }],
            ..Default::default()
        };
        let set = interprocedural_summaries(&[identity_callee(), caller]);
        let callee = &set.summaries[0];
        assert_eq!(callee.params[0].cell, SummaryCell::Overdefined);
        assert_eq!(callee.returns, SummaryCell::Overdefined);
    }

    #[test]
    fn summaries_conflicting_consts_and_unresolved_and_ambiguous() {
        let mk_caller = |callee: &str, v: i64| FunctionGraph {
            name: format!("caller{v}"),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![call_stmt(
                    callee,
                    vec![Some(Expr::Const(ConstValue::Int(v)))],
                )],
                successors: vec![],
            }],
            ..Default::default()
        };
        // Two same-named functions make `dup()` ambiguous.
        let dup_a = FunctionGraph {
            name: "dup".to_string(),
            params: vec!["x".to_string()],
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![return_stmt(Some(Expr::Var("x".to_string())))],
                successors: vec![],
            }],
            ..Default::default()
        };
        let dup_b = dup_a.clone();
        let set = interprocedural_summaries(&[
            identity_callee(),
            mk_caller("callee", 1),
            mk_caller("callee", 2),
            mk_caller("external", 0),
            mk_caller("dup", 0),
            dup_a,
            dup_b,
        ]);
        let callee = set
            .summaries
            .iter()
            .find(|s| s.function == "callee")
            .unwrap();
        // Conflicting constants 1 and 2 -> Overdefined.
        assert_eq!(callee.params[0].cell, SummaryCell::Overdefined);
        assert_eq!(callee.returns, SummaryCell::Overdefined);
        assert_eq!(set.unresolved_calls, 1);
        assert_eq!(set.ambiguous_calls, 1);
        // Ambiguous call contributed to neither `dup`.
        for s in set.summaries.iter().filter(|s| s.function == "dup") {
            assert_eq!(s.params[0].cell, SummaryCell::Unknown);
            assert_eq!(s.call_sites, 0);
        }
    }

    #[test]
    fn summaries_unit_and_mixed_returns() {
        let void_fn = FunctionGraph {
            name: "void_fn".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![unit_return_stmt()],
                successors: vec![],
            }],
            ..Default::default()
        };
        // Call evidence but no return records -> returns Unknown
        // (frontend recorded nothing; cannot distinguish from
        // unanalyzed).
        let silent = FunctionGraph {
            name: "silent".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![call_stmt("external", vec![])],
                successors: vec![],
            }],
            ..Default::default()
        };
        // Value return plus a unit exit -> Overdefined.
        let mixed = FunctionGraph {
            name: "mixed".to_string(),
            entry: 0,
            params: vec!["x".to_string()],
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    return_stmt(Some(Expr::Const(ConstValue::Int(7)))),
                    unit_return_stmt(),
                ],
                successors: vec![],
            }],
            ..Default::default()
        };
        // `return g()` — a value exit whose operand cannot be
        // summarized is Overdefined, not Unit.
        let opaque = FunctionGraph {
            name: "opaque".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![return_stmt(None)],
                successors: vec![],
            }],
            ..Default::default()
        };
        let set = interprocedural_summaries(&[void_fn, silent, mixed, opaque]);
        let by_name = |n: &str| set.summaries.iter().find(|s| s.function == n).unwrap();
        assert_eq!(by_name("void_fn").returns, SummaryCell::Unit);
        assert_eq!(by_name("silent").returns, SummaryCell::Unknown);
        assert_eq!(by_name("mixed").returns, SummaryCell::Overdefined);
        assert_eq!(by_name("opaque").returns, SummaryCell::Overdefined);
    }

    #[test]
    fn summaries_method_receiver_maps_to_self_param() {
        // `impl T { fn m(self, a) { a } }` called as `r.m(5)`.
        let method = FunctionGraph {
            name: "m".to_string(),
            qualifier: Some("T::m".to_string()),
            entry: 0,
            params: vec!["self".to_string(), "a".to_string()],
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![return_stmt(Some(Expr::Var("a".to_string())))],
                successors: vec![],
            }],
            ..Default::default()
        };
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![Statement {
                    calls: vec![CallRecord {
                        callee: "r.m".to_string(),
                        method: true,
                        receiver: Some(Expr::Const(ConstValue::Int(1))),
                        args: vec![Some(Expr::Const(ConstValue::Int(2)))],
                        pos: pos(0),
                    }],
                    ..Default::default()
                }],
                successors: vec![],
            }],
            ..Default::default()
        };
        let set = interprocedural_summaries(&[method, caller]);
        let m = set.summaries.iter().find(|s| s.function == "T::m").unwrap();
        assert_eq!(m.params[0].cell, SummaryCell::Const(ConstValue::Int(1)));
        assert_eq!(m.params[1].cell, SummaryCell::Const(ConstValue::Int(2)));
        assert_eq!(m.returns, SummaryCell::Const(ConstValue::Int(2)));
        assert_eq!(m.call_sites, 1);
    }

    #[test]
    fn summaries_skips_graphs_without_evidence() {
        // A graph with no params/calls/returns (e.g. non-Rust
        // lowering) produces no summary.
        let bare = FunctionGraph {
            name: "bare".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![stmt(vec![], vec![])],
                successors: vec![],
            }],
            ..Default::default()
        };
        let set = interprocedural_summaries(&[bare]);
        assert!(set.summaries.is_empty());
    }

    #[test]
    fn assign_function_id_stamps_entity_and_skips_deferred() {
        let mut f = FunctionGraph {
            name: "f".to_string(),
            ..Default::default()
        };
        f.assign_function_id(Path::new("src/lib.rs"));
        assert_eq!(f.function_id.as_deref(), Some("function:src/lib.rs::f"));
        let mut m = FunctionGraph {
            name: "m".to_string(),
            qualifier: Some("Type::m".to_string()),
            ..Default::default()
        };
        m.assign_function_id(Path::new("src/lib.rs"));
        assert_eq!(
            m.function_id.as_deref(),
            Some("function:src/lib.rs::Type::m")
        );
        let mut l = FunctionGraph {
            name: "<lambda@1:1>".to_string(),
            deferred: true,
            ..Default::default()
        };
        l.assign_function_id(Path::new("src/lib.rs"));
        assert!(l.function_id.is_none());
        // The `deferred` flag — not the display name — decides:
        // a non-deferred graph keeps its id even with a `<…>` name.
        let mut odd = FunctionGraph {
            name: "<custom>".to_string(),
            ..Default::default()
        };
        odd.assign_function_id(Path::new("src/lib.rs"));
        assert_eq!(
            odd.function_id.as_deref(),
            Some("function:src/lib.rs::<custom>")
        );
    }

    #[test]
    fn summaries_carry_function_id_as_entity() {
        let mut callee = identity_callee();
        callee.assign_function_id(Path::new("src/lib.rs"));
        let set = interprocedural_summaries(&[callee]);
        assert_eq!(
            set.summaries[0].entity.as_deref(),
            Some("function:src/lib.rs::callee")
        );
    }

    // ---- interprocedural constant propagation (2D/D4 consumer) ----

    /// `fn callee() { return <expr> }` — a nullary function whose
    /// return cell summarizes to a constant.
    fn const_callee(name: &str, value: i64) -> FunctionGraph {
        FunctionGraph {
            name: name.to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![return_stmt(Some(Expr::Const(ConstValue::Int(value))))],
                successors: vec![],
            }],
            ..Default::default()
        }
    }

    /// A statement pairing one call record with defs/uses — the
    /// `x = f()` shape the interprocedural consumer seeds.
    fn call_def_stmt(callee: &str, uses: Vec<VariableUse>, defs: Vec<Definition>) -> Statement {
        Statement {
            uses,
            calls: vec![CallRecord {
                callee: callee.to_string(),
                method: false,
                receiver: None,
                args: vec![],
                pos: pos(0),
            }],
            defs,
            ..Default::default()
        }
    }

    #[test]
    fn iprop_seeds_single_call_single_def() {
        let callee = const_callee("two", 2);
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    call_def_stmt("two", vec![], vec![call_rhs_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            ..Default::default()
        };
        // Intraprocedural propagation sees only `value: None` — no fact.
        assert!(constant_propagation(&caller).is_empty());
        let per_graph = constant_propagation_interprocedural(&[callee, caller]);
        assert_eq!(per_graph.len(), 2);
        assert!(per_graph[0].is_empty());
        assert_eq!(per_graph[1].len(), 1);
        assert_eq!(per_graph[1][0].variable, "x");
        assert_eq!(per_graph[1][0].value, ConstValue::Int(2));
    }

    #[test]
    fn iprop_skips_def_read_by_statement() {
        // `x = x + f()` shape: the defined variable is also read, so
        // the call result is not the definition's whole value.
        let callee = const_callee("two", 2);
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    call_def_stmt("two", vec![use_("x", 0)], vec![call_rhs_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            ..Default::default()
        };
        let per_graph = constant_propagation_interprocedural(&[callee, caller]);
        assert!(per_graph[1].is_empty());
    }

    #[test]
    fn iprop_skips_unflagged_wrapped_call() {
        // AUDIT-DF-006: `y = -f()` lowers to one call record and one
        // `value: None` def, but the RHS is not a bare call — the
        // frontend leaves `rhs_is_call` unset and the consumer must
        // not inherit the callee's raw return constant.
        let callee = const_callee("five", 5);
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    call_def_stmt("five", vec![], vec![def_val(1, "y", 0, None)]),
                    stmt(vec![use_("y", 1)], vec![]),
                ],
                successors: vec![],
            }],
            ..Default::default()
        };
        let per_graph = constant_propagation_interprocedural(&[callee, caller]);
        assert!(per_graph[1].is_empty());
    }

    #[test]
    fn iprop_skips_multi_def_and_unresolved() {
        let callee = const_callee("two", 2);
        // Two defs in the call statement (destructuring shape) — no seed.
        let destructure = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    call_def_stmt(
                        "two",
                        vec![],
                        vec![call_rhs_def(1, "a", 0), call_rhs_def(2, "b", 0)],
                    ),
                    stmt(vec![use_("a", 1), use_("b", 1)], vec![]),
                ],
                successors: vec![],
            }],
            ..Default::default()
        };
        // Unresolved callee — no summary, no seed.
        let unresolved = FunctionGraph {
            name: "other".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    call_def_stmt("missing", vec![], vec![call_rhs_def(1, "x", 0)]),
                    stmt(vec![use_("x", 1)], vec![]),
                ],
                successors: vec![],
            }],
            ..Default::default()
        };
        let per_graph =
            constant_propagation_interprocedural(&[callee.clone(), destructure, unresolved]);
        assert!(per_graph[0].is_empty());
        assert!(per_graph[1].is_empty());
        assert!(per_graph[2].is_empty());
    }

    #[test]
    fn iprop_branch_leaves_meet_per_position() {
        // `let x = if c { f() } else { h() }`: the same cloned DefId
        // lands in two branch leaves with different call results —
        // per-position seeds keep the constants separate so the join
        // meets them to Overdefined rather than picking one.
        let f = const_callee("f", 2);
        let h = const_callee("h", 5);
        let x_def = || call_rhs_def(1, "x", 0);
        let caller = FunctionGraph {
            name: "caller".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![use_("c", 0)], vec![])],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![call_def_stmt("f", vec![], vec![x_def()])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![call_def_stmt("h", vec![], vec![x_def()])],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![stmt(vec![use_("x", 4)], vec![])],
                    successors: vec![],
                },
            ],
            ..Default::default()
        };
        let per_graph = constant_propagation_interprocedural(&[f, h, caller]);
        // x is Const(2) on one path and Const(5) on the other — the
        // join is Overdefined, so no constant fact is reported.
        assert!(per_graph[2].is_empty());
    }

    // ---- effect summaries (2D/D6 item 5) ----

    #[test]
    fn vocab_entry_matches_prefix_leaf_and_boundary() {
        // Prefix entries match literally at the start only — `fs::`
        // covers unqualified `fs::read`, `std::fs::` covers the
        // qualified path.
        assert!(vocab_entry_matches("fs::", "fs::read"));
        assert!(!vocab_entry_matches("fs::", "std::fs::read"));
        assert!(vocab_entry_matches("std::fs::", "std::fs::read"));
        assert!(!vocab_entry_matches("fs::", "myfs::read"));
        assert!(vocab_entry_matches("console.", "console.log"));
        assert!(!vocab_entry_matches("console.", "console2.log"));
        // Leaf entries match whole trailing segments.
        assert!(vocab_entry_matches("read", "read"));
        assert!(vocab_entry_matches("read", "std::fs::read"));
        assert!(vocab_entry_matches("read", "x.read"));
        assert!(!vocab_entry_matches("read", "spread"));
        // `thread` ends in `read` but not on a segment boundary.
        assert!(!vocab_entry_matches("read", "thread"));
        assert!(vocab_entry_matches("Mutex::lock", "std::sync::Mutex::lock"));
    }

    #[test]
    fn call_effect_kinds_uses_language_vocab() {
        let rec = |callee: &str| CallRecord {
            callee: callee.to_string(),
            method: false,
            receiver: None,
            args: vec![],
            pos: pos(0),
        };
        assert_eq!(
            call_effect_kinds("python", &rec("open")),
            BTreeSet::from([EffectKind::Io])
        );
        // `open` is also a Rust leaf entry.
        assert!(call_effect_kinds("rust", &rec("open")).contains(&EffectKind::Io));
        // Unknown language tags yield no vocabulary.
        assert!(call_effect_kinds("cobol", &rec("open")).is_empty());
        // Go `make` is Allocation only.
        assert_eq!(
            call_effect_kinds("go", &rec("make")),
            BTreeSet::from([EffectKind::Allocation])
        );
    }

    #[test]
    fn call_effect_kinds_joins_var_receiver() {
        // Java records only the method name on method calls; joining a
        // plain-variable receiver recovers `Files.*` classification.
        let rec = CallRecord {
            callee: "probeContentType".to_string(),
            method: true,
            receiver: Some(Expr::Var("Files".to_string())),
            args: vec![],
            pos: pos(0),
        };
        assert!(call_effect_kinds("java", &rec).contains(&EffectKind::Io));
        // The same record in a language without the entry stays empty.
        assert!(call_effect_kinds("go", &rec).is_empty());
    }

    fn effect_graph(name: &str, callees: &[&str]) -> FunctionGraph {
        FunctionGraph {
            name: name.to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: callees.iter().map(|c| call_stmt(c, vec![])).collect(),
                successors: vec![],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn effect_analysis_propagates_through_same_scope_calls() {
        // helper() calls open() → helper is Io; caller() calls helper()
        // → caller inherits Io through propagation.
        let helper = effect_graph("helper", &["open"]);
        let caller = effect_graph("caller", &["helper"]);
        let set = effect_analysis(&[helper, caller], "python");
        assert_eq!(set.graph_indices, vec![0, 1]);
        assert_eq!(set.summaries.len(), 2);
        assert!(set.summaries[0].effects.contains(&EffectKind::Io));
        assert!(set.summaries[0].direct.contains(&EffectKind::Io));
        assert!(set.summaries[0].propagated_from.is_empty());
        assert_eq!(set.summaries[0].function, "helper");
        assert!(set.summaries[1].effects.contains(&EffectKind::Io));
        assert!(set.summaries[1].direct.is_empty());
        assert_eq!(set.summaries[1].propagated_from, vec!["helper".to_string()]);
    }

    #[test]
    fn effect_analysis_fixpoint_handles_chains_and_recursion() {
        // outer → mid → inner → open: effects flow through the chain.
        let inner = effect_graph("inner", &["open"]);
        let mid = effect_graph("mid", &["inner"]);
        let outer = effect_graph("outer", &["mid"]);
        // loop calls itself and open: recursion must not hang and the
        // self-edge contributes nothing new.
        let loop_fn = effect_graph("loop", &["loop", "open"]);
        let set = effect_analysis(&[inner, mid, outer, loop_fn], "python");
        assert_eq!(set.summaries.len(), 4);
        assert!(set.summaries[2].effects.contains(&EffectKind::Io));
        assert_eq!(set.summaries[2].propagated_from, vec!["mid".to_string()]);
        assert!(set.summaries[3].effects.contains(&EffectKind::Io));
        assert!(set.summaries[3]
            .propagated_from
            .contains(&"loop".to_string()));
    }

    #[test]
    fn effect_analysis_ignores_unreachable_blocks() {
        let g = FunctionGraph {
            name: "g".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![call_stmt("open", vec![])],
                    successors: vec![],
                },
            ],
            ..Default::default()
        };
        let set = effect_analysis(&[g], "python");
        assert!(set.summaries.is_empty());
    }

    #[test]
    fn effect_analysis_deferred_gets_summary_but_not_target() {
        // A deferred lambda records its own effects but is excluded
        // from resolution targets, so a call to its name is
        // unresolved rather than propagated.
        let mut cb = effect_graph("cb", &["open"]);
        cb.deferred = true;
        let caller = effect_graph("caller", &["cb"]);
        let set = effect_analysis(&[cb, caller], "python");
        assert_eq!(set.summaries.len(), 1);
        assert!(set.summaries[0].deferred);
        // `open` is an external callee and `cb` names a deferred
        // context — neither resolves to an analyzed function.
        assert_eq!(set.unresolved_calls, 2);
    }

    #[test]
    fn effect_analysis_counts_ambiguous_and_unresolved() {
        // Two same-named functions make "dup" ambiguous; "missing"
        // resolves to nothing.
        let dup_a = effect_graph("dup", &[]);
        let dup_b = effect_graph("dup", &[]);
        let caller = effect_graph("caller", &["dup", "missing"]);
        let set = effect_analysis(&[dup_a, dup_b, caller], "python");
        assert_eq!(set.ambiguous_calls, 1);
        assert_eq!(set.unresolved_calls, 1);
        assert!(set.summaries.is_empty());
    }

    #[test]
    fn effect_analysis_bounds_sites() {
        let stmts: Vec<Statement> = (0..MAX_EFFECT_SITES + 5)
            .map(|_| call_stmt("open", vec![]))
            .collect();
        let g = FunctionGraph {
            name: "g".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: stmts,
                successors: vec![],
            }],
            ..Default::default()
        };
        let set = effect_analysis(&[g], "python");
        assert_eq!(set.summaries.len(), 1);
        assert_eq!(set.summaries[0].sites.len(), MAX_EFFECT_SITES);
        assert!(set.summaries[0].sites_truncated);
        // Direct effects are unaffected by site truncation.
        assert!(set.summaries[0].direct.contains(&EffectKind::Io));
    }

    // ----- induction bounds (X10 consumer) -----

    /// A `for i in <start>..<end>`-shaped CFG mirroring the Rust
    /// lowering: header -> body/latch cycle, exit continuation.
    /// `body_extra` appends statements to the body block.
    fn induction_graph(
        start: Option<Expr>,
        end: Option<Expr>,
        inclusive: bool,
        region: Option<LoopRegion>,
        body_extra: Vec<Statement>,
    ) -> FunctionGraph {
        let mut body_stmts = vec![
            stmt(vec![], vec![def(1, "i", 1)]),
            stmt(vec![use_("i", 2)], vec![]),
        ];
        body_stmts.extend(body_extra);
        FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1],
                },
                // Header: iterator uses, edges to body and exit.
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![2, 4],
                },
                // Body: pattern def, uses, break edge to exit.
                BasicBlock {
                    id: 2,
                    statements: body_stmts,
                    successors: vec![3, 4],
                },
                // Latch: back edge to body, exit on exhaustion.
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![2, 4],
                },
                // Exit: post-loop continuation.
                BasicBlock {
                    id: 4,
                    statements: vec![stmt(vec![use_("i", 5)], vec![])],
                    successors: vec![],
                },
            ],
            inductions: vec![LoopInduction {
                var: "i".to_string(),
                start,
                end,
                inclusive,
                descending: false,
                step: None,
                pos: pos(0),
                region,
            }],
            ..Default::default()
        }
    }

    fn int_expr(i: i64) -> Expr {
        Expr::Const(ConstValue::Int(i))
    }

    #[test]
    fn induction_bounds_refines_exclusive_range() {
        let func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        let facts = induction_bounds(&func);
        // Only the in-body use is reported — the exit-block use of
        // `i` is outside the loop region.
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].lo, Some(0));
        assert_eq!(facts[0].hi, Some(9));
        assert_eq!(facts[0].use_pos, pos(2));
    }

    #[test]
    fn induction_bounds_inclusive_end() {
        let func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            true,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        let facts = induction_bounds(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].hi, Some(10));
    }

    #[test]
    fn induction_bounds_symbolic_end_stays_unbounded_above() {
        // `for i in 0..n` with `n` unknown: lower bound refines,
        // upper stays open.
        let func = induction_graph(
            Some(int_expr(0)),
            Some(Expr::Var("n".to_string())),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        let facts = induction_bounds(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].lo, Some(0));
        assert_eq!(facts[0].hi, None);
    }

    #[test]
    fn induction_bounds_skips_redefined_variable() {
        // A shadowing `let i` inside the body adds a second def —
        // the refinement is skipped conservatively.
        let func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![stmt(vec![], vec![def(2, "i", 3)])],
        );
        assert!(induction_bounds(&func).is_empty());
    }

    #[test]
    fn induction_bounds_skips_empty_range() {
        let func = induction_graph(
            Some(int_expr(10)),
            Some(int_expr(0)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        assert!(induction_bounds(&func).is_empty());
    }

    #[test]
    fn induction_bounds_requires_region() {
        let func = induction_graph(Some(int_expr(0)), Some(int_expr(10)), false, None, vec![]);
        assert!(induction_bounds(&func).is_empty());
    }

    #[test]
    fn induction_bounds_ignores_out_of_region_uses() {
        // Uses of `i` in the header (before the pattern def) are not
        // refined — the header is outside the body region.
        let mut func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.blocks[1]
            .statements
            .push(stmt(vec![use_("i", 6)], vec![]));
        let facts = induction_bounds(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].use_pos, pos(2));
    }

    #[test]
    fn induction_bounds_descending_exclusive() {
        // `for (i = 10; i > 0; i--)`: inside the body i ∈ [1, 10].
        let mut func = induction_graph(
            Some(int_expr(10)),
            Some(int_expr(0)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.inductions[0].descending = true;
        let facts = induction_bounds(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].lo, Some(1));
        assert_eq!(facts[0].hi, Some(10));
    }

    #[test]
    fn induction_bounds_descending_inclusive() {
        // `i >= 0` keeps the end value in range: i ∈ [0, 10].
        let mut func = induction_graph(
            Some(int_expr(10)),
            Some(int_expr(0)),
            true,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.inductions[0].descending = true;
        let facts = induction_bounds(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].lo, Some(0));
        assert_eq!(facts[0].hi, Some(10));
    }

    #[test]
    fn induction_bounds_descending_skips_empty_range() {
        // `for (i = 0; i > 5; i--)` never iterates.
        let mut func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(5)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.inductions[0].descending = true;
        assert!(induction_bounds(&func).is_empty());
    }

    #[test]
    fn induction_bounds_descending_symbolic_end_keeps_upper() {
        // `while i > n { i -= 1 }` from `i = 10`: the upper bound
        // from `start` still refines; the lower side stays open.
        let mut func = induction_graph(
            Some(int_expr(10)),
            Some(Expr::Var("n".to_string())),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.inductions[0].descending = true;
        let facts = induction_bounds(&func);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].lo, None);
        assert_eq!(facts[0].hi, Some(10));
    }

    // ----- induction-exit bounds (X10 exit-value consumer) -----

    /// Give the fixture's single region def (`i` in block 2) a
    /// spelled-out `i + k` / `i - k` step value, and cut the
    /// artificial break edges (blocks 2/3 → exit) so the exit block's
    /// only predecessor is the header — the pure guard-failure shape.
    fn exit_graph(
        start: i64,
        end: i64,
        inclusive: bool,
        descending: bool,
        step: i64,
    ) -> FunctionGraph {
        let mut func = induction_graph(
            Some(int_expr(start)),
            Some(int_expr(end)),
            inclusive,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.inductions[0].descending = descending;
        func.blocks[2].successors = vec![3];
        func.blocks[3].successors = vec![2];
        let op = if descending { BinOp::Sub } else { BinOp::Add };
        func.blocks[2].statements[0].defs[0].value = Some(DefValue::Expr(Expr::Binary {
            op,
            lhs: Box::new(Expr::Var("i".to_string())),
            rhs: Box::new(int_expr(step)),
        }));
        func
    }

    #[test]
    fn induction_exit_ascending_unit_step_is_exact() {
        // `i := 0; while i < 10 { i++ }` — exit value is exactly 10;
        // `interval-analysis` alone reports `[10, +inf)`.
        let func = exit_graph(0, 10, false, false, 1);
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].lo, Some(10));
        assert_eq!(facts[0].hi, Some(10));
        assert_eq!(facts[0].use_pos, pos(5));
    }

    #[test]
    fn induction_exit_step_two_bounds_overshoot() {
        // Step 2 from 0 under `i < 10`: exit is the first reachable
        // value >= 10 — [10, 11] covers both alignments.
        let func = exit_graph(0, 10, false, false, 2);
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].lo, Some(10));
        assert_eq!(facts[0].hi, Some(11));
    }

    #[test]
    fn induction_exit_descending_unit_step() {
        // `i := 10; while i > 0 { i-- }` — exit value is exactly 0.
        let func = exit_graph(10, 0, false, true, 1);
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].lo, Some(0));
        assert_eq!(facts[0].hi, Some(0));
    }

    #[test]
    fn induction_exit_inclusive_bounds() {
        // `i <= 10` exits with `i >= 11`; step 1 → exactly 11.
        let func = exit_graph(0, 10, true, false, 1);
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].lo, Some(11));
        assert_eq!(facts[0].hi, Some(11));
    }

    #[test]
    fn induction_exit_break_edge_hulls_body_interval() {
        // The stock fixture keeps break edges (blocks 2/3 → exit):
        // the seed must hull the exit interval with the in-body
        // interval — [10,10] ∪ [0,9] = [0,10].
        let mut func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.blocks[2].statements[0].defs[0].value = Some(DefValue::Expr(Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("i".to_string())),
            rhs: Box::new(int_expr(1)),
        }));
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].lo, Some(0));
        assert_eq!(facts[0].hi, Some(10));
    }

    #[test]
    fn induction_exit_empty_range_uses_start() {
        // `i := 10; while i < 0 { i++ }` never iterates — the exit
        // value is the start value.
        let func = exit_graph(10, 0, false, false, 1);
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].lo, Some(10));
        assert_eq!(facts[0].hi, Some(10));
    }

    #[test]
    fn induction_exit_propagates_past_exit_block() {
        // A use two blocks past the exit still sees the tracked
        // interval.
        let mut func = exit_graph(0, 10, false, false, 1);
        func.blocks[4].successors = vec![5];
        func.blocks.push(BasicBlock {
            id: 5,
            statements: vec![stmt(vec![use_("i", 6)], vec![])],
            successors: vec![],
        });
        let facts = induction_exit_bounds(&func);
        assert_eq!(facts.len(), 2, "facts: {facts:?}");
        assert!(facts.iter().all(|f| f.lo == Some(10) && f.hi == Some(10)));
        assert!(facts.iter().any(|f| f.use_pos == pos(6)));
    }

    #[test]
    fn induction_exit_skips_unmodeled_shapes() {
        // No step value on the region def (Python `range`/Rust `for`
        // pattern bindings land here) → skipped.
        let func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        assert!(induction_exit_bounds(&func).is_empty());

        // Non-constant step → skipped.
        let mut func = exit_graph(0, 10, false, false, 1);
        func.blocks[2].statements[0].defs[0].value = Some(DefValue::Expr(Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("i".to_string())),
            rhs: Box::new(Expr::Var("k".to_string())),
        }));
        assert!(induction_exit_bounds(&func).is_empty());

        // Symbolic end → the exit interval cannot be bounded →
        // skipped.
        let mut func = induction_graph(
            Some(int_expr(0)),
            Some(Expr::Var("n".to_string())),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.blocks[2].successors = vec![3];
        func.blocks[3].successors = vec![2];
        func.blocks[2].statements[0].defs[0].value = Some(DefValue::Expr(Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("i".to_string())),
            rhs: Box::new(int_expr(1)),
        }));
        assert!(induction_exit_bounds(&func).is_empty());
    }

    #[test]
    fn induction_exit_skips_nonpositive_step() {
        // A producer-recorded non-positive step would corrupt the
        // overshoot math — `trip_count_bounds` skips it, and the
        // exit analysis must too.
        let mut func = exit_graph(0, 10, false, false, 1);
        func.inductions[0].step = Some(-1);
        assert!(induction_exit_bounds(&func).is_empty());
    }

    // ----- trip-count bounds (X10 trip-count consumer) -----

    #[test]
    fn trip_count_ascending_unit_step() {
        // `i := 0; while i < 10 { i++ }` — ten iterations.
        let func = exit_graph(0, 10, false, false, 1);
        let facts = trip_count_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].count, 10);
        assert_eq!(facts[0].variable, "i");
        // `exit_graph` rewires the body/latch edges so the header's
        // guard edge is the only exit — the count is exact.
        assert!(facts[0].exact);
    }

    #[test]
    fn trip_count_step_and_inclusive_forms() {
        // Step 2 under `i < 10`: i = 0,2,4,6,8 → 5.
        let func = exit_graph(0, 10, false, false, 2);
        assert_eq!(trip_count_bounds(&func)[0].count, 5);
        // `i <= 10` step 1: i = 0..=10 → 11.
        let func = exit_graph(0, 10, true, false, 1);
        assert_eq!(trip_count_bounds(&func)[0].count, 11);
        // Overshoot: `i < 9` step 2 → i = 0,2,4,6,8 → 5.
        let func = exit_graph(0, 9, false, false, 2);
        assert_eq!(trip_count_bounds(&func)[0].count, 5);
    }

    #[test]
    fn trip_count_descending_and_empty() {
        // `i := 10; while i > 0 { i-- }` — ten iterations.
        let func = exit_graph(10, 0, false, true, 1);
        assert_eq!(trip_count_bounds(&func)[0].count, 10);
        // `i >= 0` step 2 descending: i = 10,8,...,0 → 6.
        let func = exit_graph(10, 0, true, true, 2);
        assert_eq!(trip_count_bounds(&func)[0].count, 6);
        // Empty range: `i := 10; while i < 0` → 0 iterations.
        let func = exit_graph(10, 0, false, false, 1);
        assert_eq!(trip_count_bounds(&func)[0].count, 0);
    }

    #[test]
    fn trip_count_uses_producer_recorded_step() {
        // `for i in range(0, 10, 2)`-style inductions carry no
        // spelled-out step def — the producer-recorded `step`
        // field supplies it.
        let mut func = induction_graph(
            Some(int_expr(0)),
            Some(int_expr(10)),
            false,
            Some(LoopRegion {
                header: 1,
                body: 2,
                latch: 3,
                exit: 4,
            }),
            vec![],
        );
        func.inductions[0].step = Some(2);
        let facts = trip_count_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].count, 5);
        // The stock fixture keeps body/latch break edges to the
        // exit block — the count is an upper bound, not exact.
        assert!(!facts[0].exact);
    }

    #[test]
    fn trip_count_unrecorded_region_is_not_exact() {
        // Without a `LoopRegion` early exits cannot be checked —
        // conservatively reported as an upper bound. The producer-
        // recorded step keeps the induction eligible (region defs
        // are unreachable without a region).
        let mut func = exit_graph(0, 10, false, false, 1);
        func.inductions[0].region = None;
        func.inductions[0].step = Some(1);
        let facts = trip_count_bounds(&func);
        assert_eq!(facts.len(), 1, "facts: {facts:?}");
        assert_eq!(facts[0].count, 10);
        assert!(!facts[0].exact);
    }

    #[test]
    fn trip_count_skips_unmodeled_shapes() {
        // Symbolic end → skipped.
        let mut func = exit_graph(0, 10, false, false, 1);
        func.inductions[0].end = Some(Expr::Var("n".to_string()));
        assert!(trip_count_bounds(&func).is_empty());

        // Open end (`start..`) → skipped.
        let mut func = exit_graph(0, 10, false, false, 1);
        func.inductions[0].end = None;
        assert!(trip_count_bounds(&func).is_empty());

        // Non-constant step → skipped.
        let mut func = exit_graph(0, 10, false, false, 1);
        func.blocks[2].statements[0].defs[0].value = Some(DefValue::Expr(Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("i".to_string())),
            rhs: Box::new(Expr::Var("k".to_string())),
        }));
        assert!(trip_count_bounds(&func).is_empty());
    }

    // ----- error-path reachability (X9 consumer) -----

    /// A `?`-shaped CFG: block 0 branches to a success continuation
    /// (1) and the shared exit (2) on the error edge; block 1 flows
    /// to exit normally.
    fn error_graph() -> FunctionGraph {
        FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![2],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            error_edges: vec![ErrorEdge {
                from: 0,
                to: 2,
                panic_calls: None,
            }],
            propagation_exits: BTreeSet::from([2]),
            ..Default::default()
        }
    }

    #[test]
    fn error_path_reports_exit_reachability() {
        let paths = error_path_analysis(&error_graph());
        assert_eq!(paths.len(), 1);
        assert_eq!((paths[0].from, paths[0].to), (0, 2));
        assert!(paths[0].reaches_exit);
        // The exit block is also reachable via the normal edge 1 -> 2,
        // so nothing is error-only.
        assert_eq!(paths[0].error_only_blocks, 0);
    }

    #[test]
    fn error_path_error_only_region() {
        // Variant where the error destination leads to a handler
        // block (3) unreachable without taking an error edge, which
        // then reaches exit.
        let mut func = error_graph();
        func.blocks[0].successors.push(3);
        func.blocks.push(BasicBlock {
            id: 3,
            statements: vec![],
            successors: vec![2],
        });
        func.error_edges.push(ErrorEdge {
            from: 0,
            to: 3,
            panic_calls: None,
        });
        let paths = error_path_analysis(&func);
        assert_eq!(paths.len(), 2);
        let handler = paths.iter().find(|p| p.to == 3).unwrap();
        // The handler merges into exit 2, which is also normally
        // reachable via 1 -> 2 — the error is absorbed, so the edge
        // does not reach exit (AUDIT-DF-010 semantics).
        assert!(!handler.reaches_exit);
        // Block 3 is reachable only via the error edge.
        assert_eq!(handler.error_only_blocks, 1);
    }

    #[test]
    fn error_path_skips_inconsistent_annotations() {
        // `to` not a successor of `from` — annotation drift; skipped.
        let mut func = error_graph();
        func.error_edges[0].to = 1;
        // 1 *is* a successor, so make it inconsistent instead:
        func.error_edges.push(ErrorEdge {
            from: 2,
            to: 0,
            panic_calls: None,
        });
        let paths = error_path_analysis(&func);
        // Edge 0->1 is consistent (1 is a successor of 0); 2->0 is not
        // (2 has no successors) and is skipped.
        assert_eq!(paths.len(), 1);
        assert_eq!((paths[0].from, paths[0].to), (0, 1));
        // From 1 the only path reaches exit 2 — but 2 is normally
        // reachable via 0 -> 2, so the error flow merges into normal
        // exit and does not propagate (AUDIT-DF-010 semantics).
        assert!(!paths[0].reaches_exit);
    }

    #[test]
    fn error_path_handler_absorbed_vs_propagating() {
        // try { f() } except { g() } — the handler merges into the
        // normal continuation: the error is absorbed.
        let mut func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    id: 3,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            error_edges: vec![ErrorEdge {
                from: 0,
                to: 2,
                panic_calls: None,
            }],
            ..Default::default()
        };
        let paths = error_path_analysis(&func);
        assert_eq!(paths.len(), 1);
        assert!(!paths[0].reaches_exit);
        assert_eq!(paths[0].error_only_blocks, 1);

        // except { return 0 } — the handler exits via a *normal*
        // return (a sink that is not a propagation exit): still
        // absorbed, reaches_exit stays false (the AUDIT-DF-010
        // residual this annotation closes).
        func.blocks[2].successors.clear();
        let paths = error_path_analysis(&func);
        assert!(!paths[0].reaches_exit);

        // except { raise } — the handler block is a recorded
        // propagation exit: the error propagates.
        func.propagation_exits = BTreeSet::from([2]);
        let paths = error_path_analysis(&func);
        assert!(paths[0].reaches_exit);
    }

    #[test]
    fn error_path_empty_without_annotations() {
        let func = FunctionGraph {
            name: "g".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![],
                successors: vec![],
            }],
            ..Default::default()
        };
        assert!(error_path_analysis(&func).is_empty());
    }

    // ----- panic-edge suppression with same-block defs (X9) -----

    /// A panic-only error edge `0 -> 1` whose single `unwrap` call on
    /// `x` sits at `call_row` inside block 0's statements.
    fn panic_block_graph(stmts: Vec<Statement>, call_pos: Option<SourcePos>) -> FunctionGraph {
        FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: stmts,
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            error_edges: vec![ErrorEdge {
                from: 0,
                to: 1,
                panic_calls: Some(vec![PanicCall {
                    method: "unwrap".to_string(),
                    receiver: Some("x".to_string()),
                    pos: call_pos,
                }]),
            }],
            propagation_exits: BTreeSet::from([1]),
            ..Default::default()
        }
    }

    /// `let x = Some(..); x.unwrap()` in one block: the same-block def
    /// preceding the call position proves the receiver safe — the edge
    /// suppresses even though the entry environment knows nothing.
    #[test]
    fn panic_suppression_folds_same_block_defs() {
        let func = panic_block_graph(vec![stmt(vec![], vec![some_def(1, "x", 0)])], Some(pos(1)));
        assert!(error_path_analysis(&func).is_empty());
    }

    /// `let x = None; x.unwrap()` in one block: the same-block def
    /// disproves safety — the edge still reports.
    #[test]
    fn panic_suppression_same_block_unsafe_def_reports() {
        let func = panic_block_graph(vec![stmt(vec![], vec![none_def(1, "x", 0)])], Some(pos(1)));
        assert_eq!(error_path_analysis(&func).len(), 1);
    }

    /// A same-block def *after* the call position does not apply:
    /// `x` proven `Some` at entry stays proven at `x.unwrap()` even
    /// though `x = None` follows textually.
    #[test]
    fn panic_suppression_ignores_defs_after_call() {
        let mut func = FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![
                BasicBlock {
                    id: 0,
                    statements: vec![stmt(vec![], vec![some_def(1, "x", 0)])],
                    successors: vec![1],
                },
                BasicBlock {
                    id: 1,
                    statements: vec![stmt(vec![], vec![none_def(2, "x", 3)])],
                    successors: vec![2],
                },
                BasicBlock {
                    id: 2,
                    statements: vec![],
                    successors: vec![],
                },
            ],
            error_edges: vec![ErrorEdge {
                from: 1,
                to: 2,
                panic_calls: Some(vec![PanicCall {
                    method: "unwrap".to_string(),
                    receiver: Some("x".to_string()),
                    pos: Some(pos(1)),
                }]),
            }],
            propagation_exits: BTreeSet::from([2]),
            ..Default::default()
        };
        // The `x = None` def at row 3 is after the call at row 1, so
        // the entry proof (Some from block 0) still holds.
        assert!(error_path_analysis(&func).is_empty());
        func.blocks[1].statements[0].defs[0].pos = pos(0);
        // Moving the unsafe def before the call disproves safety.
        assert_eq!(error_path_analysis(&func).len(), 1);
    }

    /// Var-copy defs fold through the same rule: `let y = x` where
    /// `x` is proven `Some` makes `y.unwrap()` suppressible.
    #[test]
    fn panic_suppression_var_copy_defs() {
        let mut func = panic_block_graph(
            vec![stmt(
                vec![],
                vec![def_val(1, "y", 0, Some(DefValue::Var("x".to_string())))],
            )],
            Some(pos(1)),
        );
        // Receiver is `y`; entry env proves nothing — but `x` is not
        // proven either, so this must report.
        func.error_edges[0].panic_calls.as_mut().unwrap()[0].receiver = Some("y".to_string());
        assert_eq!(error_path_analysis(&func).len(), 1);

        // With `x` proven `Some` at entry (predecessor block), the
        // copy makes `y` safe at the call.
        func.blocks.insert(
            0,
            BasicBlock {
                id: 0,
                statements: vec![stmt(vec![], vec![some_def(0, "x", 0)])],
                successors: vec![1],
            },
        );
        for (i, b) in func.blocks.iter_mut().enumerate() {
            b.id = i;
        }
        func.blocks[1].successors = vec![2];
        func.entry = 0;
        func.error_edges[0].from = 1;
        func.error_edges[0].to = 2;
        func.propagation_exits = BTreeSet::from([2]);
        assert!(error_path_analysis(&func).is_empty());
    }

    /// Payloads recorded before `PanicCall::pos` existed keep the
    /// conservative rule: any same-block def of the receiver
    /// invalidates the entry proof.
    #[test]
    fn panic_suppression_without_pos_stays_conservative() {
        let mut func = panic_block_graph(vec![stmt(vec![], vec![some_def(1, "x", 0)])], None);
        // Entry env is empty, so the def cannot prove safety either
        // way — but with an entry proof the def must still block it.
        func.blocks.insert(
            0,
            BasicBlock {
                id: 0,
                statements: vec![stmt(vec![], vec![some_def(0, "x", 0)])],
                successors: vec![1],
            },
        );
        for (i, b) in func.blocks.iter_mut().enumerate() {
            b.id = i;
        }
        func.blocks[1].successors = vec![2];
        func.entry = 0;
        func.error_edges[0].from = 1;
        func.error_edges[0].to = 2;
        func.propagation_exits = BTreeSet::from([2]);
        assert_eq!(error_path_analysis(&func).len(), 1);
    }
}
