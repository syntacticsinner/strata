//! Data-flow analysis over per-function control-flow graphs.
//!
//! This is the first increment of roadmap item 1.7. It provides:
//!
//! - A language-agnostic CFG representation (`FunctionGraph`) that
//!   frontends produce from function bodies
//! - Data-flow analyses: `reaching_definitions`, `liveness`,
//!   `dead_stores`, `use_def_chains`, `available_variables`,
//!   `available_definitions`, and `constant_propagation`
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

use std::collections::{BTreeSet, HashMap, HashSet};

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
}

impl std::fmt::Display for ConstValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConstValue::Int(i) => write!(f, "{i}"),
            ConstValue::Bool(b) => write!(f, "{b}"),
            ConstValue::Str(s) => write!(f, "{s:?}"),
        }
    }
}

/// The summarized right-hand side of a definition, when the frontend
/// could determine it syntactically.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum DefValue {
    /// The definition assigns a literal constant.
    Const(ConstValue),
    /// The definition copies another variable (`x = y`).
    Var(String),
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

/// A function lowered to a control-flow graph.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FunctionGraph {
    /// Function name (for reporting).
    pub name: String,
    /// Index of the entry block in `blocks`.
    pub entry: usize,
    /// Blocks indexed by block id.
    pub blocks: Vec<BasicBlock>,
    /// Conditional edges with their guard expressions. Empty for
    /// graphs whose frontend does not annotate branches yet;
    /// `#[serde(default)]` keeps pre-guard payloads deserializable.
    #[serde(default)]
    pub branches: Vec<BranchGuard>,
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
            last_def.insert(def.variable.as_str(), def);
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
                let reaching: Vec<Definition> = live
                    .get(&u.variable)
                    .map(|ids| {
                        ids.iter()
                            .filter_map(|id| defs_by_id.get(id).map(|d| (*d).clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                results.push(ReachingDefinition {
                    function: func.name.clone(),
                    variable: u.variable.clone(),
                    use_pos: u.pos,
                    reaching,
                });
            }
            // Apply defs: kill all live defs of the variable, add new.
            for def in &stmt.defs {
                live.insert(def.variable.clone(), vec![def.id]);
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
/// uses within a chain are sorted by position. Only definitions
/// reaching at least one use are returned.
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

    let mut chains: Vec<UseDefChain> = uses_by_def
        .into_iter()
        .filter_map(|(id, mut uses)| {
            let definition = defs.get(&id)?.clone();
            uses.sort_by_key(|u| (u.pos.row, u.pos.col));
            uses.dedup();
            Some(UseDefChain {
                function: func.name.clone(),
                definition,
                uses,
            })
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
    // live_out per block from the block-level liveness fixpoint.
    let live_out: HashMap<usize, BTreeSet<String>> = liveness(func)
        .into_iter()
        .map(|b| (b.block, b.live_out))
        .collect();

    let mut results = Vec::new();
    for block in &func.blocks {
        // Variables live at the current point, walking backward.
        let mut live = live_out.get(&block.id).cloned().unwrap_or_default();
        for stmt in block.statements.iter().rev() {
            for def in &stmt.defs {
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
    let used: HashSet<&str> = func
        .blocks
        .iter()
        .flat_map(|b| &b.statements)
        .flat_map(|s| &s.uses)
        .map(|u| u.variable.as_str())
        .collect();

    let mut results = Vec::new();
    for block in &func.blocks {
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
}

/// Run unreachable-block detection over a function CFG.
///
/// Forward reachability from the entry block over successor edges;
/// any block not visited is unreachable. Block granularity: all
/// statements in an unreachable block are dead, but a reachable block
/// may still contain dead statements (e.g., after a `return`) — that
/// finer detection is out of scope. Frontends are expected to emit
/// only structurally reachable blocks for straight-line lowering, so
/// findings typically indicate genuine dead branches (constant-folded
/// conditions the frontend did not eliminate, `if false` bodies, etc.).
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
        .map(|b| UnreachableBlock {
            function: func.name.clone(),
            block: b.id,
        })
        .collect()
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
                .flat_map(|s| s.defs.iter().map(|d| d.variable.clone()))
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
        Expr::Const(_) => {}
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
    fn meet(&self, other: &ConstLat) -> ConstLat {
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
fn const_transfer(def: &Definition, env: &HashMap<String, ConstLat>) -> ConstLat {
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
        // `env.get` returns `Option<&ConstLat>`; `Const` copies through,
        // `Overdefined` and absent (undefined on this path) do not.
        None => ConstLat::Overdefined,
    }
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

/// Compute per-block constant-propagation environments (the fixpoint
/// half of [`constant_propagation`]).
fn const_envs(func: &FunctionGraph) -> ConstEnvs {
    // predecessors
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    // Blocks unreachable from the entry never execute: exclude them
    // from the fixpoint and the result pass so their environments
    // cannot pollute reachable joins.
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

    // in[b] / out[b]: variable -> lattice value
    let mut ins: Vec<HashMap<String, ConstLat>> = vec![HashMap::new(); func.blocks.len()];
    let mut outs: Vec<HashMap<String, ConstLat>> = vec![HashMap::new(); func.blocks.len()];

    let mut changed = true;
    while changed {
        changed = false;
        for block in &func.blocks {
            if !reachable[block.id] {
                continue;
            }
            let mut new_in: HashMap<String, ConstLat> = HashMap::new();
            for &p in &preds[block.id] {
                for (var, val) in &outs[p] {
                    new_in
                        .entry(var.clone())
                        .and_modify(|e| *e = e.meet(val))
                        .or_insert_with(|| val.clone());
                }
            }
            let mut new_out = new_in.clone();
            for stmt in &block.statements {
                for def in &stmt.defs {
                    new_out.insert(def.variable.clone(), const_transfer(def, &new_out));
                }
            }
            if new_in != ins[block.id] || new_out != outs[block.id] {
                ins[block.id] = new_in;
                outs[block.id] = new_out;
                changed = true;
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
    let ConstEnvs { ins, reachable, .. } = const_envs(func);

    // Result pass: replay each reachable block, recording uses whose
    // variable is a known constant.
    let mut results = Vec::new();
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = ins[block.id].clone();
        for stmt in &block.statements {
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
            for def in &stmt.defs {
                env.insert(def.variable.clone(), const_transfer(def, &env));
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
    matches!(v, ConstValue::Bool(false) | ConstValue::Int(0))
}

/// Run branch pruning over a function CFG.
///
/// Evaluates every [`BranchGuard`] against the constant-propagation
/// environment at the end of its source block. Guards that evaluate
/// to a falsy constant ([`guard_is_false`]) mark the edge as
/// statically dead; unknown or truthy results are conservatively
/// kept. Only frontend-annotated guards participate — unannotated
/// conditional edges are never reported.
pub fn branch_pruning(func: &FunctionGraph) -> Vec<DeadBranch> {
    if func.branches.is_empty() {
        return Vec::new();
    }
    let ConstEnvs {
        outs, reachable, ..
    } = const_envs(func);
    let mut results = Vec::new();
    for g in &func.branches {
        if g.from >= outs.len() || g.to >= func.blocks.len() || !reachable[g.from] {
            continue;
        }
        if g.guard
            .eval(&outs[g.from])
            .is_some_and(|v| guard_is_false(&v))
        {
            results.push(DeadBranch {
                function: func.name.clone(),
                from: g.from,
                to: g.to,
                guard: g.guard.clone(),
            });
        }
    }
    results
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
        };
        let stores = dead_stores(&func);
        // x is used at row 1, y is used... no — y is defined but never
        // used; z is never used either.
        assert_eq!(dead_vars(&stores), vec!["y", "z"]);
        assert!(stores.iter().all(|d| d.function == "f"));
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
        };
        let chains = use_def_chains(&func);
        // def 3 (y) reaches no use and is omitted.
        assert_eq!(chains.len(), 2);
        assert_eq!(chains[0].definition.id, DefId(1));
        assert_eq!(chains[0].uses.len(), 1);
        assert_eq!(chains[0].uses[0].pos, pos(1));
        assert_eq!(chains[1].definition.id, DefId(2));
        assert_eq!(chains[1].uses.len(), 2);
        assert_eq!(chains[1].uses[0].pos, pos(3));
        assert_eq!(chains[1].uses[1].pos, pos(4));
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
        };
        let results = unreachable_blocks(&func);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].block, 2);
        assert_eq!(results[0].function, "f");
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
        };
        assert!(unreachable_blocks(&func).is_empty());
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
        };
        assert!(branch_pruning(&func).is_empty());
        // No branches recorded at all.
        let bare = FunctionGraph {
            branches: Vec::new(),
            ..func
        };
        assert!(branch_pruning(&bare).is_empty());
    }
}
