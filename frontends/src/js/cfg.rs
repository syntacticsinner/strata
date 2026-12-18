//! Control-flow graph extraction for JavaScript function bodies.
//!
//! Lowers each function-like node — `function`/`function*` declarations
//! and expressions, arrow functions, and `method_definition`s — into a
//! `strata_core::dataflow::FunctionGraph` for data-flow analyses such
//! as reaching definitions and dead-store detection — the
//! JavaScript counterpart of `rust::cfg`, `python::cfg`, `go::cfg`,
//! and `c::cfg`.
//!
//! # Supported subset
//!
//! - Declarations: `const`/`let`/`var`/`using` declarators — bound
//!   names (incl. object/array destructuring patterns) are
//!   definitions, initializer expressions are uses
//! - Assignments: `=` and op-assign (`+=`, `-=`, `??=`, ...),
//!   destructuring assignment targets, `++`/`--` update expressions
//! - Expressions: all expression forms contribute their `identifier`
//!   and `shorthand_property_identifier` uses; property names,
//!   `this`/`super`, labels, and private fields are not variable uses
//! - Control flow: `if`/`else` (incl. `else if` chains), `for`
//!   (3-clause, `for-in`, `for-of`), `while`, `do`/`while`, `switch`
//!   (with implicit fallthrough), `try`/`catch`/`finally`,
//!   `return`/`throw`, `break`/`continue` (incl. labeled jumps to an
//!   enclosing labeled `for`/`while`/`do`/`switch`), `with`
//! - Branch guards: `if`/`while`/`for(;;)`/`do`-`while` conditions
//!   that [`rhs_value`] summarizes record [`BranchGuard`]s on their
//!   outgoing edges (negated on the false edge) for the
//!   `branch-pruning` analysis
//! - Function parameters (incl. defaults, rest, and destructuring
//!   patterns) and arrow single-parameter shorthand are entry-block
//!   definitions
//! - Nested function-likes lower to their own `FunctionGraph`s; a
//!   nested declaration binds only its name in the enclosing scope,
//!   and the nested body's free variables are capture uses of the
//!   enclosing function
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - Nested function-likes are analyzed as separate graphs; captured
//!   (free) variables are recorded as uses of the enclosing function,
//!   and closures' value flow back to the enclosing scope is not
//!   modeled
//! - `class` declarations/expressions bind the class name and model
//!   `extends` heritage uses; method bodies are separate graphs whose
//!   free variables are capture uses, field initializers contribute
//!   value uses, and `static` blocks are not modeled
//! - `try`/`catch` is approximated at block granularity: the catch
//!   body is reachable from the try body's exit (and finalizer), not
//!   from every statement that might throw
//! - `switch` case values are evaluated in the head block and every
//!   case body is reachable from the discriminant (a may-analysis
//!   approximation of ordered matching); implicit fallthrough edges
//!   go to the next clause in source order
//! - `x = c ? a : b` / `let x = c ? a : b` with an identifier target
//!   lowers to real branches (condition evaluated once up front with
//!   a [`BranchGuard`], each arm binding the target with its own
//!   [`DefValue`]); `&&`/`||`/`??` and ternaries elsewhere stay
//!   straight-line
//! - `&&`/`||`/`??`/ternary short-circuiting is otherwise not
//!   modeled: all operand uses are emitted straight-line
//! - `await`/`yield`/generators are treated as ordinary expressions;
//!   suspension points are not modeled
//! - Variable identity is by name only (see `core::dataflow`);
//!   `var` hoisting and TDZ are not modeled

use std::collections::{BTreeSet, HashMap, HashSet};

use strata_core::dataflow::{
    prune_unreachable_edges, reaching_definitions, swap_cmp, BasicBlock, BinOp, BranchGuard,
    CallRecord, ConstValue, DefId, DefValue, Definition, ErrorEdge, Expr, ExprUse, FunctionGraph,
    LoopInduction, LoopRegion, ReturnValue, SourcePos, Statement, UnOp, VariableUse,
};
use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{binding_name, declared_name, function_name, is_function_like, node_text, JsFile};
use crate::depth::DepthGuard;

/// Assumptions under which CFGs (and therefore data-flow results) are
/// produced. Attach these to fact-store provenance.
pub const JS_CFG_ASSUMPTIONS: &[&str] = &[
    "nested function-likes are analyzed as separate graphs; their free variables are recorded as capture uses of the enclosing function, and closures' value flow back to the enclosing scope is not modeled",
    "class field initializers contribute value uses (bindings are not modeled) and static blocks are not modeled; extends heritage is a use",
    "try/catch is approximated: the catch body is reachable from the try body's exit, not every throwing statement (the edge is recorded as an error_edge for error-path analysis)",
    "switch case values are evaluated in the head block; every case body is reachable and clauses fall through in source order",
    "logical operators and ternaries are not short-circuit modeled except identifier-target ternary bindings (x = c ? a : b), which lower to branches with per-arm DefValues; all other operand uses are straight-line",
    "await/yield suspension points and generator semantics are not modeled",
    "var hoisting and TDZ are not modeled; variable identity is by name only",
];

/// Extract a CFG for every function-like node in the file, in source
/// order. The graph `name` is the declared or inferred binding name.
pub fn function_graphs(file: &JsFile) -> Vec<FunctionGraph> {
    function_graphs_with_variants(file)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Extract CFGs paired with the [`Variant`] constraints implied by the
/// file. JavaScript has no build-constraint syntax, so every graph is
/// agnostic; the pairing keeps the CLI uniform with constrained
/// languages.
pub fn function_graphs_with_variants(file: &JsFile) -> Vec<(FunctionGraph, Variant)> {
    let mut graphs = graphs_for(file.tree.root_node(), &file.source);
    for (graph, _) in graphs.iter_mut() {
        graph.assign_function_id(file.path());
    }
    graphs
}

/// Lower every function-like node under `root` into a
/// [`FunctionGraph`]/[`Variant`] pair, in source order. Shared with the
/// TypeScript frontend (`ts::cfg`), whose grammar reuses the
/// JavaScript function-like node kinds.
pub(crate) fn graphs_for(root: Node, source: &str) -> Vec<(FunctionGraph, Variant)> {
    let mut graphs = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if is_function_like(node.kind()) {
            graphs.push((build_function(source, node), Variant::agnostic()));
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    graphs.reverse();
    for (graph, _) in graphs.iter_mut() {
        prune_unreachable_edges(graph);
    }
    graphs
}

fn pos_of(node: &Node) -> SourcePos {
    let p = node.start_position();
    SourcePos {
        row: p.row,
        col: p.column,
    }
}

fn build_function(source: &str, func: Node) -> FunctionGraph {
    // Only bound function-likes name a real callable; anonymous ones
    // (`<anonymous@…>`/`<default>` display names) are deferred contexts
    // with no call-graph entity (AUDIT-DF-005).
    let deferred = binding_name(&func, source).is_none();
    let name = function_name(&func, source);

    let mut b = CfgBuilder::new(source);
    let entry = b.new_block();
    b.current = Some(entry);

    // Parameters are entry definitions; default values are uses.
    // Names (with `<paramN>` placeholders for destructured patterns)
    // are recorded on the graph for interprocedural summaries
    // (2D/D4) — one entry per formal parameter so call arguments
    // stay positionally aligned.
    let mut params = Vec::new();
    if let Some(plist) = func.child_by_field_name("parameters") {
        params = b.param_bindings(plist);
    }
    // Arrow shorthand `x => ...`: a bare `parameter` field.
    if let Some(param) = func.child_by_field_name("parameter") {
        params
            .push(param_name(param, source).unwrap_or_else(|| format!("<param{}>", params.len())));
        let (uses, mut defs) = b.pattern_parts(param);
        // `x = x` keeps the incoming environment value so
        // interprocedural summary seeds reach return expressions.
        for def in &mut defs {
            def.value = Some(DefValue::Var(def.variable.clone()));
        }
        if !uses.is_empty() || !defs.is_empty() || !b.pending_calls.is_empty() {
            b.emit(Statement {
                uses,
                defs,
                ..Default::default()
            });
        }
    }

    if let Some(body) = func.child_by_field_name("body") {
        if body.kind() == "statement_block" {
            b.gen_node(body);
        } else {
            // Expression-bodied arrow: `x => x + 1` — the body is an
            // implicit return value for interprocedural summaries.
            b.gen_effect_expr(body);
            let rv = ReturnValue {
                expr: expr_summary(body, source),
                unit: false,
                pos: pos_of(&body),
            };
            b.emit(Statement {
                returns: vec![rv],
                ..Default::default()
            });
        }
    }

    let qualifier = scope_qualifier(func, source).map(|c| format!("{c}::{name}"));
    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        params,
        qualifier,
        deferred,
        branches: b.branches,
        error_edges: b.error_edges,
        propagation_exits: b.propagation_exits,
        inductions: b.inductions,
        ..Default::default()
    }
}

/// Break target for the innermost breakable construct (loop or switch).
struct BreakCtx {
    target: usize,
}

/// Continue target for the innermost loop.
struct LoopCtx {
    continue_target: usize,
}

/// Break/continue targets implied by an enclosing labeled breakable
/// statement (`L: for ...`, `L: switch ...`).
struct LabelTargets {
    /// Block reached by `break L` (the construct's exit/join).
    break_target: usize,
    /// Block reached by `continue L`; `None` for `switch`, which
    /// cannot be continued.
    continue_target: Option<usize>,
}

struct CfgBuilder<'a> {
    source: &'a str,
    blocks: Vec<BasicBlock>,
    /// Fallthrough block; `None` means the current path is dead
    /// (ended by `return`/`throw`/`break`/`continue`).
    current: Option<usize>,
    next_def: usize,
    break_stack: Vec<BreakCtx>,
    loop_stack: Vec<LoopCtx>,
    /// Label name → break/continue targets of the enclosing labeled
    /// breakable statement. Entries live only while that statement's
    /// body is being generated.
    label_targets: HashMap<String, LabelTargets>,
    /// Label of the labeled statement currently being generated, when
    /// its inner statement is a breakable construct; consumed by the
    /// inner generator to register [`Self::label_targets`].
    pending_label: Option<String>,
    /// Conditional edges annotated with their guard expressions
    /// (roadmap 2.2 branch guards), consumed by `branch-pruning`.
    branches: Vec<BranchGuard>,
    /// Exception-flow edges (capability X9): try-exit → catch edges
    /// recorded by [`Self::gen_try`].
    error_edges: Vec<ErrorEdge>,
    /// Blocks where an uncaught `throw` kills the path (X9
    /// propagation exits) — see `docs/decisions/uncaught-propagation-exits.md`.
    propagation_exits: BTreeSet<usize>,
    /// Call records gathered while computing a statement's uses,
    /// drained into [`Statement::calls`] by [`Self::emit`].
    pending_calls: Vec<CallRecord>,
    /// Canonical loop-induction bounds recognized at lowering time
    /// (capability X10): `for (init; var <cmp> end; step)` clauses
    /// with a single positive step. Shared with `ts::cfg`.
    inductions: Vec<LoopInduction>,
}

impl<'a> CfgBuilder<'a> {
    fn new(source: &'a str) -> Self {
        CfgBuilder {
            source,
            blocks: Vec::new(),
            current: None,
            next_def: 0,
            break_stack: Vec::new(),
            loop_stack: Vec::new(),
            label_targets: HashMap::new(),
            pending_label: None,
            branches: Vec::new(),
            error_edges: Vec::new(),
            propagation_exits: BTreeSet::new(),
            pending_calls: Vec::new(),
            inductions: Vec::new(),
        }
    }

    fn new_block(&mut self) -> usize {
        let id = self.blocks.len();
        self.blocks.push(BasicBlock {
            id,
            statements: Vec::new(),
            successors: Vec::new(),
        });
        id
    }

    fn def(&mut self, variable: &str, pos: SourcePos) -> Definition {
        let id = self.next_def;
        self.next_def += 1;
        Definition {
            id: DefId(id),
            variable: variable.to_string(),
            pos,
            value: None,
            rhs_is_call: false,
            uninitialized: false,
        }
    }

    /// Append a statement to the current block, if the path is live.
    /// Call records gathered while computing the statement's uses
    /// attach here; on a dead path they are discarded with it.
    fn emit(&mut self, mut stmt: Statement) {
        stmt.calls = std::mem::take(&mut self.pending_calls);
        if let Some(c) = self.current {
            self.blocks[c].statements.push(stmt);
        }
    }

    fn edge(&mut self, from: usize, to: usize) {
        self.blocks[from].successors.push(to);
    }

    /// Record an edge taken on the exception path (capability X9):
    /// the successor edge plus an [`ErrorEdge`] annotation consumed
    /// by `error-path` analysis.
    fn edge_error(&mut self, from: usize, to: usize) {
        self.edge(from, to);
        self.error_edges.push(ErrorEdge {
            from,
            to,
            panic_calls: None,
        });
    }

    /// Record a conditional edge guarded by `guard`: taking `from ->
    /// to` requires the guard to hold. The sibling edge gets the
    /// negated guard so a statically-known condition prunes exactly
    /// one side.
    fn edge_guarded(&mut self, from: usize, to: usize, guard: &Expr) {
        self.edge(from, to);
        self.branches.push(BranchGuard {
            from,
            to,
            guard: guard.clone(),
        });
    }

    /// Summarize a condition expression into a guard [`Expr`] for
    /// branch pruning; `None` when [`rhs_value`] cannot express it
    /// (calls, ternaries, `??`, unsupported operators).
    fn guard_expr(&self, cond: Node) -> Option<Expr> {
        rhs_value(cond, self.source).map(def_to_expr)
    }

    /// Record the exit/continue targets of a labeled breakable
    /// statement so `break L`/`continue L` inside it resolve to this
    /// construct rather than the innermost one. Called by the
    /// loop/switch generators once their target blocks exist; a no-op
    /// unless [`Self::pending_label`] is set.
    fn register_label_targets(&mut self, break_target: usize, continue_target: Option<usize>) {
        if let Some(name) = self.pending_label.take() {
            self.label_targets.insert(
                name,
                LabelTargets {
                    break_target,
                    continue_target,
                },
            );
        }
    }

    /// Process all named children of a block-like node in order.
    /// Dead fallthrough does not stop the scan: `return`/`throw` kill
    /// the path, but control-flow constructs create fresh blocks.
    fn gen_seq(&mut self, container: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut cursor = container.walk();
        for child in container.named_children(&mut cursor) {
            if self.current.is_none() {
                // Dead fallthrough: lower remaining siblings into an
                // unreachable orphan block so post-`return`/`throw`
                // dead code stays visible to `unreachable-blocks`.
                self.current = Some(self.new_block());
            }
            self.gen_node(child);
        }
    }

    fn gen_node(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "statement_block" => self.gen_seq(node),
            "lexical_declaration" | "variable_declaration" | "using_declaration" => {
                self.gen_declaration(node)
            }
            "expression_statement" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.gen_effect_expr(child);
                }
            }
            "if_statement" => self.gen_if(node),
            "for_statement" => self.gen_for(node),
            "for_in_statement" | "for_of_statement" => self.gen_for_in_of(node),
            "while_statement" => self.gen_while(node),
            "do_statement" => self.gen_do(node),
            "switch_statement" => self.gen_switch(node),
            "try_statement" => self.gen_try(node),
            "return_statement" => self.gen_return(node),
            "throw_statement" => {
                self.emit_expr_stmt(node);
                if let Some(b) = self.current {
                    self.propagation_exits.insert(b);
                }
                self.current = None;
            }
            "break_statement" | "continue_statement" => self.gen_jump(node),
            "labeled_statement" => self.gen_labeled(node),
            "class_declaration" | "class" | "abstract_class_declaration" => {
                self.gen_class_decl(node)
            }
            // Nested function declarations bind only their name in the
            // enclosing scope; the body is a separate graph.
            "function_declaration" | "generator_function_declaration" => {
                self.gen_nested_function_decl(node)
            }
            // TypeScript declarations without runtime CFG semantics
            // (types never exist at runtime; enum/namespace member
            // details are not modeled) bind only their name.
            "interface_declaration"
            | "type_alias_declaration"
            | "enum_declaration"
            | "internal_module"
            | "ambient_declaration" => self.gen_nested_function_decl(node),
            "with_statement" => {
                // `with (obj) stmt`: object uses, body statements.
                if let Some(obj) = node.child_by_field_name("object") {
                    self.emit_reads(obj);
                }
                if let Some(body) = node.child_by_field_name("body") {
                    self.gen_node(body);
                }
            }
            // `debugger`, empty statements, and class static blocks
            // have no data-flow effect in the enclosing function.
            "debugger_statement" | "empty_statement" | "class_static_block" => {}
            _ => self.emit_expr_stmt(node),
        }
    }

    /// Emit the data-flow effect of an expression-position node:
    /// assignments and updates produce definitions, sequences and
    /// parentheses recurse, everything else contributes uses.
    fn gen_effect_expr(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "assignment_expression" | "augmented_assignment_expression" => self.gen_assign(node),
            "update_expression" => self.gen_update(node),
            // `for (let i = 0; ...)` initializers are declarations:
            // bound names are definitions, initializer expressions uses.
            "lexical_declaration" | "variable_declaration" | "using_declaration" => {
                self.gen_declaration(node)
            }
            "sequence_expression" | "parenthesized_expression" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.gen_effect_expr(child);
                }
            }
            _ => self.emit_expr_stmt(node),
        }
    }

    /// Emit uses of an expression-ish node into the current block.
    fn emit_expr_stmt(&mut self, node: Node) {
        self.emit_reads(node);
    }

    /// Emit a read-only statement covering both variable uses and
    /// compound-expression uses of `node`.
    fn emit_reads(&mut self, node: Node) {
        let uses = self.node_uses(node);
        let expr_uses = self.expr_uses_in(node);
        if uses.is_empty() && expr_uses.is_empty() && self.pending_calls.is_empty() {
            return;
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs: vec![],

            ..Default::default()
        });
    }

    /// `return [expr]`: emits the operand's uses plus a
    /// [`ReturnValue`] marker for interprocedural summaries — a bare
    /// `return` is a unit exit, an unsummarizable operand a value
    /// exit. The path dies after.
    fn gen_return(&mut self, node: Node) {
        let operand = node
            .named_children(&mut node.walk())
            .find(|c| c.kind() != "comment");
        let rv = ReturnValue {
            expr: operand.and_then(|e| expr_summary(e, self.source)),
            unit: operand.is_none(),
            pos: pos_of(&node),
        };
        let uses = self.node_uses(node);
        let expr_uses = self.expr_uses_in(node);
        self.emit(Statement {
            uses,
            expr_uses,
            returns: vec![rv],

            ..Default::default()
        });
        self.current = None;
    }

    /// Compound expressions read inside an expression subtree —
    /// the [`ExprUse`] counterpart of [`Self::node_uses`].
    fn expr_uses_in(&self, node: Node) -> Vec<ExprUse> {
        let mut out = Vec::new();
        collect_expr_uses(node, self.source, &mut out);
        out
    }

    /// `const`/`let`/`var`/`using` declarations: `variable_declarator`
    /// children bind names (defs) and evaluate initializers (uses).
    fn gen_declaration(&mut self, node: Node) {
        let mut cursor = node.walk();
        for decl in node.named_children(&mut cursor) {
            if decl.kind() != "variable_declarator" {
                continue;
            }
            let mut uses = Vec::new();
            let mut defs = Vec::new();
            let mut expr_uses = Vec::new();
            if let Some(name) = decl.child_by_field_name("name") {
                let (u, d) = self.pattern_parts(name);
                uses.extend(u);
                defs.extend(d);
            }
            if let Some(value) = decl.child_by_field_name("value") {
                // `let x = c ? a : b` with an identifier name: real
                // branches with per-arm `DefValue`s.
                let v = unwrap_value(value);
                if v.kind() == "ternary_expression" {
                    if let Some(name) = decl.child_by_field_name("name") {
                        if name.kind() == "identifier" && self.gen_ternary_bind(name, v) {
                            continue;
                        }
                    }
                }
                uses.extend(self.node_uses(value));
                expr_uses.extend(self.expr_uses_in(value));
                // `let x = <literal|ident>`: record the summarized RHS
                // for constant propagation (simple bindings only).
                if defs.len() == 1
                    && decl
                        .child_by_field_name("name")
                        .is_some_and(|n| n.kind() == "identifier")
                {
                    defs[0].value = rhs_value(value, self.source);
                    defs[0].rhs_is_call = is_bare_call(value);
                }
            }
            if !uses.is_empty()
                || !defs.is_empty()
                || !expr_uses.is_empty()
                || !self.pending_calls.is_empty()
            {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs,

                    ..Default::default()
                });
            }
        }
    }

    /// `x = e`, `x.y = e`, `{a, b} = e`, `x += e`.
    fn gen_assign(&mut self, node: Node) {
        let is_augmented = node.kind() == "augmented_assignment_expression";
        // `x = c ? a : b` with an identifier target: real branches
        // with per-arm `DefValue`s.
        if !is_augmented {
            if let (Some(l), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) {
                let r = unwrap_value(r);
                if r.kind() == "ternary_expression" && self.gen_ternary_bind(l, r) {
                    return;
                }
            }
        }
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut expr_uses = Vec::new();

        if let Some(right) = node.child_by_field_name("right") {
            uses.extend(self.node_uses(right));
            expr_uses.extend(self.expr_uses_in(right));
        }
        if let Some(left) = node.child_by_field_name("left") {
            let (u, d) = self.assign_target_parts(left, is_augmented);
            uses.extend(u);
            defs.extend(d);
            expr_uses.extend(self.expr_uses_in(left));
        }
        // `x = <literal|ident>`: record the summarized RHS for
        // constant propagation (plain identifier targets only).
        // Compound assigns (`x += e`) record the spelled-out
        // `x <op> e` value for arithmetic ops so they feed constant
        // propagation and satisfy induction update shapes.
        if defs.len() == 1 {
            if let (Some(l), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) {
                if l.kind() == "identifier" {
                    if is_augmented {
                        defs[0].value = node
                            .child_by_field_name("operator")
                            .and_then(|op| compound_assign_op(node_text(&op, self.source)))
                            .and_then(|bop| {
                                expr_summary(r, self.source).map(|re| {
                                    DefValue::Expr(Expr::Binary {
                                        op: bop,
                                        lhs: Box::new(Expr::Var(
                                            node_text(&l, self.source).to_string(),
                                        )),
                                        rhs: Box::new(re),
                                    })
                                })
                            });
                    } else {
                        defs[0].value = rhs_value(r, self.source);
                        defs[0].rhs_is_call = is_bare_call(r);
                    }
                }
            }
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// `x = c ? a : b` (and `let x = c ? a : b`) with an identifier
    /// target: real branches — the condition's reads evaluate once
    /// up front, guarded edges pick between two arm blocks that each
    /// bind the target with that arm's [`DefValue`] summary. Returns
    /// `false` for non-identifier targets, dead paths, and malformed
    /// ternaries (the caller then takes the flat path). Nested
    /// ternaries inside the arms stay flat.
    fn gen_ternary_bind(&mut self, target: Node, ternary: Node) -> bool {
        if self.current.is_none() || target.kind() != "identifier" {
            return false;
        }
        let (Some(cond), Some(cons), Some(alt)) = (
            ternary.child_by_field_name("condition"),
            ternary.child_by_field_name("consequence"),
            ternary.child_by_field_name("alternative"),
        ) else {
            return false;
        };

        let c = self.current.unwrap();
        self.emit_reads(cond);
        let then_b = self.new_block();
        let else_b = self.new_block();
        let join = self.new_block();
        match self.guard_expr(cond) {
            Some(g) => {
                self.edge_guarded(c, then_b, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(c, else_b, &neg);
            }
            None => {
                self.edge(c, then_b);
                self.edge(c, else_b);
            }
        }

        for (arm_b, arm) in [(then_b, cons), (else_b, alt)] {
            self.current = Some(arm_b);
            let mut d = self.def(node_text(&target, self.source), pos_of(&target));
            d.value = rhs_value(arm, self.source);
            d.rhs_is_call = is_bare_call(arm);
            let uses = self.node_uses(arm);
            let expr_uses = self.expr_uses_in(arm);
            self.emit(Statement {
                uses,
                expr_uses,
                defs: vec![d],

                ..Default::default()
            });
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
        true
    }

    /// `++x` / `x--`: the argument is read and written when it is a
    /// plain identifier; other shapes contribute uses only.
    /// Identifier targets record the spelled-out `x + 1`/`x - 1`
    /// value so updates feed constant propagation and induction
    /// update shapes.
    fn gen_update(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut expr_uses = Vec::new();
        if let Some(arg) = node.child_by_field_name("argument") {
            let (u, mut d) = self.assign_target_parts(arg, true);
            uses.extend(u);
            if d.len() == 1 && arg.kind() == "identifier" {
                let bop = node.child_by_field_name("operator").and_then(|op| {
                    match node_text(&op, self.source) {
                        "++" => Some(BinOp::Add),
                        "--" => Some(BinOp::Sub),
                        _ => None,
                    }
                });
                if let Some(bop) = bop {
                    d[0].value = Some(DefValue::Expr(Expr::Binary {
                        op: bop,
                        lhs: Box::new(Expr::Var(node_text(&arg, self.source).to_string())),
                        rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                    }));
                }
            }
            defs.extend(d);
            expr_uses.extend(self.expr_uses_in(arg));
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// Uses and definitions for an assignment target. Identifiers are
    /// definitions (`=`) or use+definition (op-assign/`++`/`--`);
    /// destructuring patterns bind their elements; member/subscript
    /// targets evaluate as uses.
    fn assign_target_parts(
        &mut self,
        node: Node,
        reads_target: bool,
    ) -> (Vec<VariableUse>, Vec<Definition>) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return Default::default();
        }
        match node.kind() {
            "identifier" => {
                let name = node_text(&node, self.source).to_string();
                let pos = pos_of(&node);
                let uses = if reads_target {
                    vec![VariableUse {
                        variable: name.clone(),
                        pos,
                    }]
                } else {
                    Vec::new()
                };
                (uses, vec![self.def(&name, pos)])
            }
            "parenthesized_expression" => {
                let inner = node.named_children(&mut node.walk()).next().unwrap_or(node);
                self.assign_target_parts(inner, reads_target)
            }
            // TypeScript wrappers around assignment targets
            // (`(x as T) = v`, `x! = v`).
            "non_null_expression"
            | "as_expression"
            | "satisfies_expression"
            | "type_assertion"
            | "instantiation_expression" => {
                if let Some(inner) = ts_value_child(node) {
                    self.assign_target_parts(inner, reads_target)
                } else {
                    (self.node_uses(node), Vec::new())
                }
            }
            "object_pattern" | "array_pattern" => self.pattern_parts(node),
            _ => (self.node_uses(node), Vec::new()),
        }
    }

    /// Uses and definitions contributed by a binding pattern
    /// (`{a, b: c}`, `[x, , y = f()]`, `...rest`). Identifier leaves
    /// are definitions; `assignment_pattern` defaults contribute uses;
    /// member/subscript targets inside patterns contribute uses.
    fn pattern_parts(&mut self, node: Node) -> (Vec<VariableUse>, Vec<Definition>) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return Default::default();
        }
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        match node.kind() {
            "identifier" => {
                let name = node_text(&node, self.source).to_string();
                defs.push(self.def(&name, pos_of(&node)));
            }
            "shorthand_property_identifier_pattern" => {
                let name = node_text(&node, self.source).to_string();
                defs.push(self.def(&name, pos_of(&node)));
            }
            "object_pattern" | "array_pattern" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    let (u, d) = self.pattern_parts(child);
                    uses.extend(u);
                    defs.extend(d);
                }
            }
            "assignment_pattern" => {
                // `name = default` / `{a = f()}`: left binds, right uses.
                if let Some(left) = node.child_by_field_name("left") {
                    let (u, d) = self.pattern_parts(left);
                    uses.extend(u);
                    defs.extend(d);
                }
                if let Some(right) = node.child_by_field_name("right") {
                    uses.extend(self.node_uses(right));
                }
            }
            "rest_pattern" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    let (u, d) = self.pattern_parts(child);
                    uses.extend(u);
                    defs.extend(d);
                }
            }
            "object_assignment_pattern" => {
                // `{a = f()}` / `{a: {b} = g()}` inside a pattern.
                if let Some(left) = node.child_by_field_name("left") {
                    let (u, d) = self.pattern_parts(left);
                    uses.extend(u);
                    defs.extend(d);
                }
                if let Some(right) = node.child_by_field_name("right") {
                    uses.extend(self.node_uses(right));
                }
            }
            "pair_pattern" => {
                // A computed key `[expr]` is evaluated; plain property
                // keys are not uses.
                if let Some(key) = node.child_by_field_name("key") {
                    if key.kind() == "computed_property_name" {
                        uses.extend(self.node_uses(key));
                    }
                }
                if let Some(value) = node.child_by_field_name("value") {
                    let (u, d) = self.pattern_parts(value);
                    uses.extend(u);
                    defs.extend(d);
                }
            }
            "parenthesized_expression" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    let (u, d) = self.pattern_parts(child);
                    uses.extend(u);
                    defs.extend(d);
                }
            }
            // TypeScript parameter wrappers: `x: T`, `x?: T`,
            // `x: T = v`, `{a}: T`. The `type` annotation contributes
            // no uses; `value` is the default expression.
            "required_parameter" | "optional_parameter" => {
                let target = node
                    .child_by_field_name("pattern")
                    .or_else(|| node.child_by_field_name("name"));
                if let Some(target) = target {
                    let (u, d) = self.pattern_parts(target);
                    uses.extend(u);
                    defs.extend(d);
                }
                if let Some(value) = node.child_by_field_name("value") {
                    uses.extend(self.node_uses(value));
                }
            }
            // Member/subscript destructuring targets and anything else
            // evaluate as uses.
            _ => uses.extend(self.node_uses(node)),
        }
        (uses, defs)
    }

    /// Definitions for one `formal_parameters` node: every bound name
    /// is a definition; default values contribute uses. Returns the
    /// parameter names in order for [`FunctionGraph::params`] —
    /// `<paramN>` placeholders keep positional alignment for
    /// destructured patterns (`function f({a, b}, c)`). Bound names
    /// also get `x = x` self-summaries so interprocedural summary
    /// seeds reach return expressions.
    fn param_bindings(&mut self, params: Node) -> Vec<String> {
        let mut names = Vec::new();
        let mut cursor = params.walk();
        for param in params.named_children(&mut cursor) {
            if param.kind() == "comment" {
                continue;
            }
            names.push(
                param_name(param, self.source).unwrap_or_else(|| format!("<param{}>", names.len())),
            );
            let (uses, mut defs) = self.pattern_parts(param);
            for def in &mut defs {
                def.value = Some(DefValue::Var(def.variable.clone()));
            }
            if !uses.is_empty() || !defs.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    defs,
                    ..Default::default()
                });
            }
        }
        names
    }

    /// `if (cond) cons [else alt]`.
    fn gen_if(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        if self.current.is_none() {
            return;
        }
        let cond_node = node.child_by_field_name("condition");
        if let Some(cond) = cond_node {
            self.emit_reads(cond);
        }
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let then_b = self.new_block();

        let alternative = node.child_by_field_name("alternative");
        let else_b = alternative.map(|_| self.new_block());
        let false_target = else_b.unwrap_or(join);
        match cond_node.and_then(|n| self.guard_expr(n)) {
            Some(g) => {
                self.edge_guarded(c, then_b, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(c, false_target, &neg);
            }
            None => {
                self.edge(c, then_b);
                self.edge(c, false_target);
            }
        }

        self.current = Some(then_b);
        if let Some(cons) = node.child_by_field_name("consequence") {
            self.gen_node(cons);
        }
        if let Some(t) = self.current.take() {
            self.edge(t, join);
        }

        if let (Some(eb), Some(alt)) = (else_b, alternative) {
            self.current = Some(eb);
            // `else_clause` wraps a single statement (or `if_statement`
            // for `else if`).
            let inner = alt
                .named_children(&mut alt.walk())
                .find(|c| c.kind() != "comment")
                .unwrap_or(alt);
            self.gen_node(inner);
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
    }

    /// `for (init; cond; incr) body`, `for (x in/of y) body`.
    fn gen_for(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let init = node.child_by_field_name("initializer");
        let cond = node.child_by_field_name("condition");
        let update = node.child_by_field_name("increment");
        let body = node.child_by_field_name("body");

        // `for (;;)`-style: condition may be an `empty_statement`.
        let has_cond = cond.is_some_and(|cnd| !matches!(cnd.kind(), "empty_statement" | ";"));
        let cond_node = if has_cond { cond } else { None };

        if let Some(init) = init {
            if !matches!(init.kind(), "empty_statement" | ";") {
                self.current = Some(c);
                self.gen_effect_expr(init);
                if self.current.is_none() {
                    return;
                }
            }
        }
        let c = self.current.unwrap_or(c);

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();
        let update_b = update.map(|_| self.new_block());
        let continue_target = update_b.unwrap_or(cond_b);
        self.register_label_targets(done, Some(continue_target));

        self.edge(c, cond_b);
        self.current = Some(cond_b);
        if let Some(cond) = cond_node {
            self.emit_reads(cond);
        }
        if cond_node.is_some() {
            match cond_node.and_then(|n| self.guard_expr(n)) {
                Some(g) => {
                    self.edge_guarded(cond_b, body_b, &g);
                    let neg = Expr::Unary {
                        op: UnOp::Not,
                        expr: Box::new(g),
                    };
                    self.edge_guarded(cond_b, done, &neg);
                }
                None => {
                    self.edge(cond_b, body_b);
                    self.edge(cond_b, done);
                }
            }
        } else {
            // Infinite loop: only `break` reaches `done`.
            self.edge(cond_b, body_b);
        }

        self.current = Some(body_b);
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx { continue_target });
        if let Some(body) = body {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, continue_target);
        }

        if let (Some(ub), Some(update)) = (update_b, update) {
            self.current = Some(ub);
            self.gen_effect_expr(update);
            // The update always runs at the end of an iteration that
            // reaches it; simple statements cannot kill the path.
            self.edge(ub, cond_b);
        }
        self.current = Some(done);
        if let Some(ind) = self.for_induction(node, cond_b, body_b, update_b, done) {
            self.inductions.push(ind);
        }
    }

    /// Recognize `for (init; var <cmp> end; step)` induction — the
    /// three-clause `for` shape (`for (let i = 0; i < n; i++)`,
    /// `for (i = 0; i <= n; i += k)`, `for (let i = n; i > 0; i--)`).
    /// Only `<`/`<=`/`>`/`>=` conditions with the variable on the
    /// left and a single constant step toward `end` record; every
    /// other shape stays unmodeled. Shared with `ts::cfg`.
    fn for_induction(
        &self,
        node: Node,
        cond_b: usize,
        body_b: usize,
        update_b: Option<usize>,
        done: usize,
    ) -> Option<LoopInduction> {
        // Condition: `var <cmp> end`, variable on either side —
        // `end > var` flips the comparison. When both sides are
        // identifiers, try the left binding first, then the right
        // (`n > i` updates `i`, not `n`).
        let cond = node.child_by_field_name("condition")?;
        if cond.kind() != "binary_expression" {
            return None;
        }
        let op = cond.child_by_field_name("operator")?;
        let op_text = node_text(&op, self.source);
        let lhs = cond.child_by_field_name("left")?;
        let rhs = cond.child_by_field_name("right")?;
        let pos = pos_of(&cond);
        for (var_side, end_side, op_text) in
            [(lhs, rhs, op_text), (rhs, lhs, flip_cmp_text(op_text))]
        {
            if var_side.kind() != "identifier" {
                continue;
            }
            let (inclusive, descending) = match op_text {
                "<" => (false, false),
                "<=" => (true, false),
                ">" => (false, true),
                ">=" => (true, true),
                _ => continue,
            };
            let var = node_text(&var_side, self.source).to_string();
            let Some(end) = expr_summary(end_side, self.source) else {
                continue;
            };
            if let Some(ind) = self.for_induction_for(
                node, cond_b, body_b, update_b, done, var, end, inclusive, descending, pos,
            ) {
                return Some(ind);
            }
        }
        None
    }

    /// The update/init checks shared by every `for`-clause induction
    /// candidate: a single constant step on `var` toward `end` and a
    /// best-effort summarized start.
    #[allow(clippy::too_many_arguments)]
    fn for_induction_for(
        &self,
        node: Node,
        cond_b: usize,
        body_b: usize,
        update_b: Option<usize>,
        done: usize,
        var: String,
        end: Expr,
        inclusive: bool,
        descending: bool,
        pos: SourcePos,
    ) -> Option<LoopInduction> {
        // The update must be a single constant step on `var`,
        // directed toward `end`.
        let update = node.child_by_field_name("increment")?;
        if !self.is_step(update, &var, descending) {
            return None;
        }

        // `start` is best-effort from the initializer (`let i = e`,
        // `var i = e`, `i = e`); anything else leaves it open.
        let start = self.for_init_start(node, &var);

        Some(LoopInduction {
            var,
            start,
            end: Some(end),
            inclusive,
            descending,
            step: None,
            pos,
            region: Some(LoopRegion {
                header: cond_b,
                body: body_b,
                latch: update_b.unwrap_or(cond_b),
                exit: done,
            }),
        })
    }

    /// Summary of the `for` initializer's bound for `var`, when the
    /// initializer binds it (`let/var i = e` or `i = e`). Anything
    /// else — no initializer, a different target, multiple
    /// declarators — yields `None`.
    fn for_init_start(&self, node: Node, var: &str) -> Option<Expr> {
        let init = node.child_by_field_name("initializer")?;
        let (target, value) = match init.kind() {
            "lexical_declaration" | "variable_declaration" => {
                let mut cursor = init.walk();
                let mut declarators = init
                    .children(&mut cursor)
                    .filter(|c| c.kind() == "variable_declarator");
                let d = declarators.next()?;
                if declarators.next().is_some() {
                    return None;
                }
                (
                    d.child_by_field_name("name")?,
                    d.child_by_field_name("value"),
                )
            }
            "assignment_expression" => (
                init.child_by_field_name("left")?,
                init.child_by_field_name("right"),
            ),
            _ => return None,
        };
        if target.kind() != "identifier" || node_text(&target, self.source) != var {
            return None;
        }
        value.and_then(|v| expr_summary(v, self.source))
    }

    /// Whether `update` is a single constant step on `var` directed
    /// toward the loop bound: `var++`/`++var`, `var += k`, or
    /// `var = var + k` / `var = k + var` ascending; `var--`/`--var`,
    /// `var -= k`, or `var = var - k` descending (`var = k - var` is
    /// not monotone and never matches).
    fn is_step(&self, update: Node, var: &str, descending: bool) -> bool {
        let is_var = |n: Node| n.kind() == "identifier" && node_text(&n, self.source) == var;
        let pos_const = |e: &Expr| matches!(e, Expr::Const(ConstValue::Int(k)) if *k > 0);
        match update.kind() {
            "update_expression" => {
                let want = if descending { "--" } else { "++" };
                update
                    .child_by_field_name("operator")
                    .is_some_and(|op| node_text(&op, self.source) == want)
                    && update.child_by_field_name("argument").is_some_and(is_var)
            }
            "augmented_assignment_expression" => {
                let want = if descending { "-=" } else { "+=" };
                update
                    .child_by_field_name("operator")
                    .is_some_and(|op| node_text(&op, self.source) == want)
                    && update.child_by_field_name("left").is_some_and(is_var)
                    && update
                        .child_by_field_name("right")
                        .and_then(|r| expr_summary(r, self.source))
                        .is_some_and(|e| pos_const(&e))
            }
            "assignment_expression" => {
                let Some(left) = update.child_by_field_name("left") else {
                    return false;
                };
                if !is_var(left) {
                    return false;
                }
                let Some(right) = update.child_by_field_name("right") else {
                    return false;
                };
                let want_op = if descending { BinOp::Sub } else { BinOp::Add };
                match expr_summary(right, self.source) {
                    Some(Expr::Binary { op, lhs, rhs }) if op == want_op => {
                        if descending {
                            // `i = i - k` only — `i = k - i` is not
                            // a monotone step.
                            matches!(&*lhs, Expr::Var(v) if *v == var) && pos_const(&rhs)
                        } else {
                            let var_side = |e: &Expr| matches!(e, Expr::Var(v) if *v == var);
                            var_side(&lhs) && pos_const(&rhs) || var_side(&rhs) && pos_const(&lhs)
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `for (left in/of right) body` — `right` is evaluated once; the
    /// loop variable re-binds each iteration.
    fn gen_for_in_of(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let eval_b = self.new_block();
        let loop_b = self.new_block();
        let body_b = self.new_block();
        let done = self.new_block();

        self.edge(c, eval_b);
        self.current = Some(eval_b);
        if let Some(right) = node.child_by_field_name("right") {
            self.emit_reads(right);
        }
        self.edge(eval_b, loop_b);
        self.edge(loop_b, body_b);
        self.edge(loop_b, done); // collection may be empty

        self.current = Some(body_b);
        if let Some(left) = node.child_by_field_name("left") {
            // `for (const k of xs)` / `for (k of xs)` / destructuring:
            // the left side binds each iteration.
            let (uses, defs) = self.for_left_parts(left);
            if !uses.is_empty() || !defs.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    defs,
                    ..Default::default()
                });
            }
        }
        self.register_label_targets(done, Some(loop_b));
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: loop_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, loop_b);
        }
        self.current = Some(done);
    }

    /// Binding parts for a `for-in`/`for-of` left side. With a `let`/
    /// `const`/`var` kind field the left is a fresh binding; a bare
    /// member/subscript left assigns into an existing target (uses
    /// only).
    fn for_left_parts(&mut self, left: Node) -> (Vec<VariableUse>, Vec<Definition>) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return Default::default();
        }
        match left.kind() {
            "identifier" | "object_pattern" | "array_pattern" => self.pattern_parts(left),
            "parenthesized_expression" => {
                let inner = left.named_children(&mut left.walk()).next().unwrap_or(left);
                self.for_left_parts(inner)
            }
            // TypeScript wrappers in `for` left positions.
            "non_null_expression"
            | "as_expression"
            | "satisfies_expression"
            | "type_assertion"
            | "instantiation_expression" => match ts_value_child(left) {
                Some(inner) => self.for_left_parts(inner),
                None => (self.node_uses(left), Vec::new()),
            },
            _ => (self.node_uses(left), Vec::new()),
        }
    }

    /// `while (cond) body`.
    fn gen_while(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();

        self.edge(c, cond_b);
        self.current = Some(cond_b);
        let cond_node = node.child_by_field_name("condition");
        if let Some(cond) = cond_node {
            self.emit_reads(cond);
        }
        match cond_node.and_then(|n| self.guard_expr(n)) {
            Some(g) => {
                self.edge_guarded(cond_b, body_b, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(cond_b, done, &neg);
            }
            None => {
                self.edge(cond_b, body_b);
                self.edge(cond_b, done);
            }
        }

        self.current = Some(body_b);
        self.register_label_targets(done, Some(cond_b));
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: cond_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b);
        }

        // X10 while-style slice: `while var <cmp> end { ...;
        // var++ / var += k / var = var + k }` records induction
        // bounds when the update is the region's single definition
        // positioned so no use can observe the post-update value.
        // Shared with `ts::cfg`.
        if let Some(cond) = cond_node {
            if let Some(ind) = self.while_induction(cond, c, cond_b, body_b, done) {
                self.inductions.push(ind);
            }
        }
        self.current = Some(done);
    }

    /// X10 while-style slice: recognize `while var <cmp> end` with a
    /// single constant-step update of `var` inside the body and
    /// record the induction bounds. Mirrors the Rust `while`
    /// producer — `<`/`<=`/`>`/`>=` conditions with the variable on
    /// the left; the step must be `var++`/`var--`, `var += k`/
    /// `var -= k`, or `var = var + k`/`var = var - k` with `k` a
    /// positive integer constant, direction-matched to the
    /// comparison. The update must be the region's *single*
    /// definition of `var`, live in a block whose only successor is
    /// the condition header, with no later use of `var` in that
    /// block. `start` is the last pre-header `var` definition when
    /// its value summarizes to an expression. Shared with `ts::cfg`.
    fn while_induction(
        &self,
        cond: Node,
        pre: usize,
        header: usize,
        body: usize,
        exit: usize,
    ) -> Option<LoopInduction> {
        let guard = self.guard_expr(cond)?;
        let Expr::Binary { op, lhs, rhs } = &guard else {
            return None;
        };
        // `var <cmp> end` with the variable on either side — `end >
        // var` normalizes to `var < end` via `swap_cmp`. When both
        // sides are variables, try the left binding first, then the
        // right (`n > i` updates `i`, not `n`).
        let pos = pos_of(&cond);
        for (var_side, end_side, op) in [(&**lhs, &**rhs, *op), (&**rhs, &**lhs, swap_cmp(*op))] {
            let Expr::Var(var) = var_side else {
                continue;
            };
            let (inclusive, descending) = match op {
                BinOp::Lt => (false, false),
                BinOp::Le => (true, false),
                BinOp::Gt => (false, true),
                BinOp::Ge => (true, true),
                _ => continue,
            };
            if let Some(ind) = self.while_induction_for(
                var.clone(),
                end_side.clone(),
                inclusive,
                descending,
                pre,
                header,
                body,
                exit,
                pos,
            ) {
                return Some(ind);
            }
        }
        None
    }

    /// The region/def/update checks shared by every `while`-induction
    /// candidate: exactly one in-region def of `var`, a constant
    /// step toward `end`, no post-update uses, and a summarized
    /// pre-header start.
    #[allow(clippy::too_many_arguments)]
    fn while_induction_for(
        &self,
        var: String,
        end: Expr,
        inclusive: bool,
        descending: bool,
        pre: usize,
        header: usize,
        body: usize,
        exit: usize,
        pos: SourcePos,
    ) -> Option<LoopInduction> {
        // Loop region: descendants of `body` that can reach `header`
        // — the condition block doubles as latch (`continue` and the
        // back edge both target it), so `bwd(header)` covers every
        // loop-internal block while excluding the pre-header and
        // post-loop code.
        let n = self.blocks.len();
        let mut fwd = vec![false; n];
        let mut stack = vec![body];
        while let Some(b) = stack.pop() {
            if b >= n || fwd[b] {
                continue;
            }
            fwd[b] = true;
            stack.extend(self.blocks[b].successors.iter().copied());
        }
        let mut preds = vec![Vec::new(); n];
        for (b, block) in self.blocks.iter().enumerate() {
            for &s in &block.successors {
                if s < n {
                    preds[s].push(b);
                }
            }
        }
        let mut bwd = vec![false; n];
        let mut stack = vec![header];
        while let Some(b) = stack.pop() {
            if b >= n || bwd[b] {
                continue;
            }
            bwd[b] = true;
            stack.extend(preds[b].iter().copied());
        }
        let in_region: Vec<bool> = (0..n).map(|i| fwd[i] && bwd[i]).collect();

        // Exactly one definition of `var` in the region — the
        // update. The consumer re-checks this count, but gathering
        // the def here lets us validate its shape and position.
        let mut defs = 0usize;
        let mut found = None;
        for (i, &r) in in_region.iter().enumerate() {
            if !r {
                continue;
            }
            for (si, stmt) in self.blocks[i].statements.iter().enumerate() {
                for d in &stmt.defs {
                    if d.variable == var {
                        defs += 1;
                        found = Some((i, si, d));
                    }
                }
            }
        }
        if defs != 1 {
            return None;
        }
        let (def_block, def_stmt, def) = found?;

        // The update must step `var` toward `end` by a positive
        // integer constant — the def's spelled-out `x <op> e` value
        // (`i++` → `i + 1`, `i += k` → `i + k`, `i = i + k` →
        // `i + k` ascending; `i--`/`i -= k`/`i = i - k` descending).
        // `i = k - i` is not monotone and never matches.
        let pos_const = |e: &Expr| matches!(e, Expr::Const(ConstValue::Int(k)) if *k > 0);
        match &def.value {
            Some(DefValue::Expr(Expr::Binary { op, lhs, rhs })) => {
                let var_side = |e: &Expr| matches!(e, Expr::Var(v) if *v == var);
                let ok = if descending {
                    *op == BinOp::Sub && var_side(lhs) && pos_const(rhs)
                } else {
                    *op == BinOp::Add
                        && (var_side(lhs) && pos_const(rhs) || var_side(rhs) && pos_const(lhs))
                };
                if !ok {
                    return None;
                }
            }
            _ => return None,
        }

        // The update's block must exit only to the header — nothing
        // in-region executes after it within an iteration.
        let succ = &self.blocks[def_block].successors;
        if succ.is_empty() || !succ.iter().all(|&s| s == header) {
            return None;
        }
        // No use of `var` may follow the update in its own block (the
        // def statement's own RHS read is fine — it sees the old
        // value).
        for stmt in &self.blocks[def_block].statements[def_stmt + 1..] {
            if stmt.uses.iter().any(|u| u.variable == var)
                || stmt.expr_uses.iter().any(|u| expr_has_var(&u.expr, &var))
            {
                return None;
            }
        }

        // Start: the last definition of `var` in the pre-header
        // block, when its value summarizes to an expression.
        let mut start = None;
        'outer: for stmt in self.blocks[pre].statements.iter().rev() {
            for d in stmt.defs.iter().rev() {
                if d.variable == var {
                    start = match &d.value {
                        Some(DefValue::Const(c)) => Some(Expr::Const(c.clone())),
                        Some(DefValue::Expr(e)) => Some(e.clone()),
                        Some(DefValue::Var(v)) => Some(Expr::Var(v.clone())),
                        _ => None,
                    };
                    break 'outer;
                }
            }
        }

        Some(LoopInduction {
            var,
            start,
            end: Some(end),
            inclusive,
            descending,
            step: None,
            pos,
            region: Some(LoopRegion {
                header,
                body,
                latch: header,
                exit,
            }),
        })
    }

    /// `do body while (cond)`.
    fn gen_do(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();

        self.edge(c, body_b);
        self.current = Some(body_b);
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: cond_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b);
        }

        self.current = Some(cond_b);
        let cond_node = node.child_by_field_name("condition");
        if let Some(cond) = cond_node {
            self.emit_reads(cond);
        }
        self.register_label_targets(done, Some(cond_b));
        match cond_node.and_then(|n| self.guard_expr(n)) {
            Some(g) => {
                self.edge_guarded(cond_b, body_b, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(cond_b, done, &neg);
            }
            None => {
                self.edge(cond_b, body_b);
                self.edge(cond_b, done);
            }
        }
        self.current = Some(done);
    }

    /// `switch (value) { case v: ... default: ... }`. Case values are
    /// evaluated in the head block; every case body is reachable from
    /// the discriminant (may-analysis approximation of ordered
    /// matching); clauses fall through to the next in source order.
    fn gen_switch(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let head = self.new_block();
        self.edge(c, head);
        self.current = Some(head);

        if let Some(value) = node.child_by_field_name("value") {
            self.emit_reads(value);
        }

        // Case value expressions are evaluated in the head block.
        let mut cases: Vec<Node> = Vec::new();
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for child in body.named_children(&mut cursor) {
                match child.kind() {
                    "switch_case" => {
                        if let Some(value) = child.child_by_field_name("value") {
                            self.emit_reads(value);
                        }
                        cases.push(child);
                    }
                    "switch_default" => cases.push(child),
                    _ => {}
                }
            }
        }

        // `break` inside a case targets the switch join.
        self.register_label_targets(join, None);
        self.break_stack.push(BreakCtx { target: join });
        // Implicit fallthrough: a case exit that is still live flows
        // into the next clause in source order; `break`/`return`/
        // `throw`/`continue` already killed the path.
        let mut pending_exit: Option<usize> = None;
        for case in cases {
            let cb = self.new_block();
            self.edge(head, cb);
            if let Some(prev) = pending_exit.take() {
                self.edge(prev, cb);
            }
            self.current = Some(cb);
            // `switch_case`/`switch_default` carry repeated `body`
            // fields — generate each statement in order.
            let mut cursor = case.walk();
            for stmt in case.children_by_field_name("body", &mut cursor) {
                self.gen_node(stmt);
            }
            pending_exit = self.current.take();
        }
        self.break_stack.pop();
        if let Some(t) = pending_exit.take() {
            // The last clause falls through to the join.
            self.edge(t, join);
        }
        self.edge(head, join); // no case matched
        self.current = Some(join);
    }

    /// `try {} catch (e) {} finally {}` — approximated: the catch body
    /// is reachable from the try body's exit and the finalizer runs on
    /// both paths.
    fn gen_try(&mut self, node: Node) {
        let Some(c) = self.current else { return };
        let _ = c;

        let join = self.new_block();
        let finalizer_b = node
            .child_by_field_name("finalizer")
            .map(|_| self.new_block());
        let after_try = finalizer_b.unwrap_or(join);

        // Try body.
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_seq(body);
        }
        let try_exit = self.current.take();

        // Catch clause.
        let handler = node.child_by_field_name("handler");
        let catch_b = handler.map(|_| self.new_block());
        if let (Some(cb), Some(h)) = (catch_b, handler) {
            self.current = Some(cb);
            // `catch (e)` binds the parameter in the handler scope.
            if let Some(param) = h.child_by_field_name("parameter") {
                let (uses, defs) = self.pattern_parts(param);
                if !uses.is_empty() || !defs.is_empty() || !self.pending_calls.is_empty() {
                    self.emit(Statement {
                        uses,
                        defs,
                        ..Default::default()
                    });
                }
            }
            if let Some(hbody) = h.child_by_field_name("body") {
                self.gen_seq(hbody);
            }
            if let Some(t) = self.current.take() {
                self.edge(t, after_try);
            }
        }

        // Approximation: exceptions are modeled at block granularity —
        // the catch body is reachable from the try body's exit. That
        // edge only fires on the exception path, so it is recorded as
        // an error edge (X9).
        if let (Some(te), Some(cb)) = (try_exit, catch_b) {
            self.edge_error(te, cb);
            self.edge(te, after_try);
        } else if let Some(te) = try_exit {
            self.edge(te, after_try);
        }

        // Finalizer runs on both paths.
        if let (Some(fb), Some(fin)) = (finalizer_b, node.child_by_field_name("finalizer")) {
            self.current = Some(fb);
            if let Some(fbody) = fin.child_by_field_name("body") {
                self.gen_seq(fbody);
            }
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
            // The catch path also flows through the finalizer: edge
            // catch exit into fb is handled above via after_try == fb.
        }
        self.current = Some(join);
    }

    /// `L: stmt` — arms label targets when the inner statement is a
    /// breakable construct.
    fn gen_labeled(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let label = node
            .child_by_field_name("label")
            .map(|l| node_text(&l, self.source).to_string());
        let inner = node.child_by_field_name("body");

        if label.is_some()
            && inner.as_ref().is_some_and(|i| {
                matches!(
                    i.kind(),
                    "for_statement"
                        | "for_in_statement"
                        | "for_of_statement"
                        | "while_statement"
                        | "do_statement"
                        | "switch_statement"
                )
            })
        {
            self.pending_label = label.clone();
        }
        if let Some(inner) = inner {
            self.gen_node(inner);
        }
        self.pending_label = None;
        if let Some(name) = label {
            self.label_targets.remove(&name);
        }
    }

    /// `break` / `continue`: edge to the target and the fallthrough
    /// path dies. A label resolves through [`Self::label_targets`] to
    /// the enclosing labeled breakable's exit/continue block; unknown
    /// labels and `continue` to a labeled `switch` fall back to the
    /// innermost breakable/loop binding.
    fn gen_jump(&mut self, node: Node) {
        if let Some(c) = self.current {
            let is_break = node.kind() == "break_statement";
            let label = node
                .child_by_field_name("label")
                .map(|l| node_text(&l, self.source).to_string());
            let labeled = label.as_deref().and_then(|name| {
                self.label_targets.get(name).and_then(|t| {
                    if is_break {
                        Some(t.break_target)
                    } else {
                        t.continue_target
                    }
                })
            });
            let target = labeled.or_else(|| {
                if is_break {
                    self.break_stack.last().map(|b| b.target)
                } else {
                    self.loop_stack.last().map(|l| l.continue_target)
                }
            });
            if let Some(t) = target {
                self.edge(c, t);
            }
        }
        self.current = None;
    }

    /// `class X extends Y { ... }` as a statement: binds the class name
    /// and models heritage uses. Method bodies are separate graphs;
    /// field initializers and static blocks are not modeled.
    fn gen_class_decl(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut expr_uses = Vec::new();
        if let Some(name) = node.child_by_field_name("name") {
            defs.push(self.def(node_text(&name, self.source), pos_of(&name)));
        }
        // `class_heritage` (`extends expr`) is a direct child of the
        // class node; `class_body` holds methods (separate graphs —
        // their free variables are capture uses of the enclosing
        // function) and field initializers (their value expressions
        // are uses; bindings are not modeled). Static blocks stay
        // unmodeled.
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "class_heritage" {
                uses.extend(self.node_uses(child));
                expr_uses.extend(self.expr_uses_in(child));
            } else if child.kind() == "class_body" {
                let mut body_cursor = child.walk();
                for member in child.named_children(&mut body_cursor) {
                    match member.kind() {
                        k if is_function_like(k) => {
                            uses.extend(fn_capture_uses(member, self.source));
                        }
                        "field_definition" | "public_field_definition" => {
                            if let Some(value) = member.child_by_field_name("value") {
                                uses.extend(self.node_uses(value));
                                expr_uses.extend(self.expr_uses_in(value));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if !uses.is_empty()
            || !defs.is_empty()
            || !expr_uses.is_empty()
            || !self.pending_calls.is_empty()
        {
            self.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
        }
    }

    /// Nested `function`/`function*` declaration inside a body: binds
    /// only its name; the body is analyzed as its own graph. Free
    /// variables of the body are capture uses of the enclosing
    /// function.
    fn gen_nested_function_decl(&mut self, node: Node) {
        let mut uses = if is_function_like(node.kind()) {
            fn_capture_uses(node, self.source)
        } else {
            Vec::new()
        };
        if let Some(name) = node.child_by_field_name("name") {
            let name = node_text(&name, self.source).to_string();
            let pos = pos_of(&node);
            let def = self.def(&name, pos);
            self.emit(Statement {
                uses: std::mem::take(&mut uses),
                defs: vec![def],

                expr_uses: Vec::new(),

                ..Default::default()
            });
        } else if !uses.is_empty() || !self.pending_calls.is_empty() {
            self.emit(Statement {
                uses,
                ..Default::default()
            });
        }
    }

    /// Variable uses in an expression subtree. Only `identifier` and
    /// `shorthand_property_identifier` nodes count: property names,
    /// `this`/`super`, labels, private fields, and nested function
    /// interiors use distinct node kinds/scopes and are skipped.
    /// Call records are gathered alongside for [`Statement::calls`].
    fn node_uses(&mut self, node: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_uses(node, self.source, &mut out);
        collect_calls(node, self.source, &mut self.pending_calls);
        out
    }
}

/// Variables a nested function-like reads from enclosing scopes:
/// uses in its own graph with no reaching definition inside it
/// (parameters and locals are local to the nested function). Mirrors
/// the Rust closure-capture rule in `rust::cfg`.
fn fn_capture_uses(func: Node, source: &str) -> Vec<VariableUse> {
    let graph = build_function(source, func);
    let mut seen = HashSet::new();
    reaching_definitions(&graph)
        .into_iter()
        .filter(|r| r.reaching.is_empty())
        .filter(|r| seen.insert(r.variable.clone()))
        .map(|r| VariableUse {
            variable: r.variable,
            pos: r.use_pos,
        })
        .collect()
}

/// Collect variable-use positions from an expression subtree.
fn collect_uses(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" | "shorthand_property_identifier" => {
            out.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        // TypeScript wrappers contribute the uses of their value
        // expression only; the type side is erased.
        "non_null_expression" | "as_expression" | "satisfies_expression"
        | "type_assertion" | "instantiation_expression" => {
            if let Some(inner) = ts_value_child(node) {
                collect_uses(inner, source, out);
            }
            return;
        }
        // Nested scopes: function bodies and class bodies are analyzed
        // as separate graphs; heritage is handled by gen_class_decl.
        // A nested function-like's free variables are capture uses of
        // the enclosing function.
        k if is_function_like(k) => {
            out.extend(fn_capture_uses(node, source));
            return;
        }
        "class_body"
        | "class_static_block"
        | "method_definition"
        | "field_definition"
        | "public_field_definition"
        // TypeScript type positions never produce value uses.
        | "type_annotation"
        | "type_arguments"
        | "type_parameters"
        | "implements_clause"
        | "extends_type_clause"
        | "type_predicate_annotation"
        | "asserts_annotation"
        | "interface_body"
        | "enum_body"
        | "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_uses(child, source, out);
    }
}

/// Collect compound-expression uses from an expression subtree.
/// Every `binary_expression`/`unary_expression` node that
/// [`rhs_value`] summarizes to a [`DefValue::Expr`] tree is recorded
/// at its own position; children are still visited so nested
/// subexpressions (`a + (b * c)`) each get their own use. Traversal
/// scope rules mirror [`collect_uses`]: TypeScript wrappers are
/// transparent, nested function/class bodies and type positions are
/// skipped.
fn collect_expr_uses(node: Node, source: &str, out: &mut Vec<ExprUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "binary_expression" | "unary_expression" => {
            if let Some(DefValue::Expr(
                e @ (Expr::Unary { .. } | Expr::Binary { .. }),
            )) = rhs_value(node, source)
            {
                out.push(ExprUse {
                    expr: e,
                    pos: pos_of(&node),
                });
            }
        }
        // TypeScript wrappers contribute the uses of their value
        // expression only; the type side is erased.
        "non_null_expression" | "as_expression" | "satisfies_expression"
        | "type_assertion" | "instantiation_expression" => {
            if let Some(inner) = ts_value_child(node) {
                collect_expr_uses(inner, source, out);
            }
            return;
        }
        // Nested scopes: function bodies and class bodies are analyzed
        // as separate graphs; heritage is handled by gen_class_decl.
        k if is_function_like(k) => return,
        "class_body"
        | "class_static_block"
        | "method_definition"
        | "field_definition"
        | "public_field_definition"
        // TypeScript type positions never produce value uses.
        | "type_annotation"
        | "type_arguments"
        | "type_parameters"
        | "implements_clause"
        | "extends_type_clause"
        | "type_predicate_annotation"
        | "asserts_annotation"
        | "interface_body"
        | "enum_body"
        | "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_expr_uses(child, source, out);
    }
}

/// The value expression inside a TypeScript wrapper node
/// (`x!`, `x as T`, `x satisfies T`, `<T>x`, `f<T>`); `None` for other
/// kinds. Type-side children are never returned.
/// Strip value-position wrappers — parentheses and TS `as`/`satisfies`/
/// `non_null`/`type_assertion`/`instantiation` expressions — to find
/// the effective expression.
fn unwrap_value(mut node: Node) -> Node {
    loop {
        let inner = match node.kind() {
            "parenthesized_expression" => node.named_children(&mut node.walk()).next(),
            _ => ts_value_child(node),
        };
        match inner {
            Some(i) => node = i,
            None => return node,
        }
    }
}

fn ts_value_child(node: Node) -> Option<Node> {
    match node.kind() {
        "instantiation_expression" => node.child_by_field_name("function"),
        // `<T>expr`: the type precedes the expression.
        "type_assertion" => node.named_children(&mut node.walk()).last(),
        "non_null_expression" | "as_expression" | "satisfies_expression" => {
            node.named_children(&mut node.walk()).next()
        }
        _ => None,
    }
}

/// Summarize an assignment/declaration right-hand side for constant
/// propagation: literals become [`DefValue::Const`], bare identifiers
/// become [`DefValue::Var`] copies, parenthesized expressions unwrap,
/// unary `-`/`+` on integer literals negates; everything else
/// (calls, arithmetic, templates, `null`, floats, bigints) is `None`.
/// `true` when `node` is exactly one call — `f(...)`, `o.f(...)` —
/// the `x = f()` shape. `new F(...)` records a [`CallRecord`] but
/// stays `false` here: a constructor result is never the plain
/// function's return constant, so the interprocedural consumer must
/// not seed it. Parentheses and the TypeScript value wrappers
/// (`as`/`satisfies`/`!`/instantiation) unwrap since they preserve
/// the call result; `await`, unary/binary operators, member access,
/// and every other wrapper stay `false`. Feeds
/// [`Definition::rhs_is_call`] for the interprocedural
/// constant-propagation consumer (AUDIT-DF-006).
fn is_bare_call(node: Node) -> bool {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return false;
    }
    match node.kind() {
        "parenthesized_expression" => node
            .named_children(&mut node.walk())
            .next()
            .is_some_and(is_bare_call),
        "non_null_expression"
        | "as_expression"
        | "satisfies_expression"
        | "type_assertion"
        | "instantiation_expression" => ts_value_child(node).is_some_and(is_bare_call),
        "call_expression" => true,
        _ => false,
    }
}

fn rhs_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match node.kind() {
        // TypeScript wrappers are transparent for the summarized value.
        "non_null_expression"
        | "as_expression"
        | "satisfies_expression"
        | "type_assertion"
        | "instantiation_expression" => {
            ts_value_child(node).and_then(|inner| rhs_value(inner, source))
        }
        "parenthesized_expression" => node
            .named_children(&mut node.walk())
            .next()
            .and_then(|inner| rhs_value(inner, source)),
        "number" => js_int(node_text(&node, source)).map(|i| DefValue::Const(ConstValue::Int(i))),
        "string" => {
            let text = node_text(&node, source);
            let inner = text
                .strip_prefix('"')
                .or_else(|| text.strip_prefix('\''))
                .and_then(|t| t.strip_suffix(|c| c == '"' || c == '\''))
                .unwrap_or(text);
            Some(DefValue::Const(ConstValue::Str(inner.to_string())))
        }
        "true" => Some(DefValue::Const(ConstValue::Bool(true))),
        "false" => Some(DefValue::Const(ConstValue::Bool(false))),
        // `undefined` is a grammar keyword, not an identifier, so it
        // lands here rather than in the `identifier` arm. It stays
        // distinct from `null` (`ConstValue::Undefined`) while behaving
        // identically in every analysis.
        "null" => Some(DefValue::Const(ConstValue::Null)),
        "undefined" => Some(DefValue::Const(ConstValue::Undefined)),
        "identifier" => Some(DefValue::Var(node_text(&node, source).to_string())),
        "unary_expression" => unary_def_value(node, source),
        "binary_expression" => binary_def_value(node, source),
        _ => None,
    }
}

/// Summarize a binary-operator node into [`DefValue::Expr`] when both
/// operands are themselves summarizable.
fn binary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    let (op_text, left, right) = binary_parts(node, source)?;
    let op = binop(op_text)?;
    Some(DefValue::Expr(Expr::Binary {
        op,
        lhs: Box::new(def_to_expr(rhs_value(left, source)?)),
        rhs: Box::new(def_to_expr(rhs_value(right, source)?)),
    }))
}

/// Extract `(operator text, left, right)` from a binary-expression
/// node, tolerating grammars that expose `left`/`right`/`operator`
/// fields differently.
fn binary_parts<'s, 't>(node: Node<'t>, source: &'s str) -> Option<(&'s str, Node<'t>, Node<'t>)> {
    let left = node
        .child_by_field_name("left")
        .or_else(|| node.named_children(&mut node.walk()).next())?;
    let right = node
        .child_by_field_name("right")
        .or_else(|| node.named_children(&mut node.walk()).last())?;
    let op = node
        .child_by_field_name("operator")
        .map(|n| node_text(&n, source))
        .or_else(|| {
            node.children(&mut node.walk())
                .find(|c| !c.is_named())
                .map(|c| node_text(&c, source))
        })?;
    Some((op, left, right))
}

/// Map an operator token to a [`BinOp`]; unsupported operators
/// (bitwise, shifts, `in`, `is`, `instanceof`, ...) return `None`.
/// Map a compound-assignment operator token (`+=`, `-=`, ...) to the
/// [`BinOp`] spelling of `x <op> e`; operators without an `Expr`
/// spelling (`**=`, `<<=`, `>>=`, `>>>=`, `&&=`, `||=`, `??=`,
/// bitwise) return `None`.
fn compound_assign_op(text: &str) -> Option<BinOp> {
    Some(match text {
        "+=" => BinOp::Add,
        "-=" => BinOp::Sub,
        "*=" => BinOp::Mul,
        "/=" => BinOp::Div,
        "%=" => BinOp::Rem,
        _ => return None,
    })
}

/// `true` when `expr` mentions `var` — used by the while-induction
/// recognizer to reject updates followed by in-block uses.
/// Flip a comparison operator text when the variable sits on the
/// right side of the condition (`end > var` → `var < end`). Non-
/// comparison operators pass through unchanged and are rejected by
/// the direction match.
fn flip_cmp_text(op: &str) -> &str {
    match op {
        "<" => ">",
        "<=" => ">=",
        ">" => "<",
        ">=" => "<=",
        _ => op,
    }
}

fn expr_has_var(expr: &Expr, var: &str) -> bool {
    match expr {
        Expr::Var(v) => v == var,
        Expr::Unary { expr, .. } => expr_has_var(expr, var),
        Expr::Binary { lhs, rhs, .. } => expr_has_var(lhs, var) || expr_has_var(rhs, var),
        _ => false,
    }
}

fn binop(text: &str) -> Option<BinOp> {
    Some(match text {
        "+" => BinOp::Add,
        "-" => BinOp::Sub,
        "*" => BinOp::Mul,
        "/" => BinOp::Div,
        "%" => BinOp::Rem,
        "==" | "===" => BinOp::Eq,
        "!=" | "!==" => BinOp::Ne,
        "<" => BinOp::Lt,
        "<=" => BinOp::Le,
        ">" => BinOp::Gt,
        ">=" => BinOp::Ge,
        "&&" | "and" => BinOp::And,
        "||" | "or" => BinOp::Or,
        _ => return None,
    })
}

/// Convert a [`DefValue`] leaf summary into an [`Expr`] operand.
fn def_to_expr(d: DefValue) -> Expr {
    match d {
        DefValue::Const(c) => Expr::Const(c),
        DefValue::Var(v) => Expr::Var(v),
        DefValue::Variant(v) => Expr::Variant(v),
        DefValue::Expr(e) => e,
    }
}

/// Summarize an expression for call arguments, receivers, and return
/// operands: the [`rhs_value`] leaf summary converted to an [`Expr`]
/// tree; `None` for unsummarizable expressions.
fn expr_summary(node: Node, source: &str) -> Option<Expr> {
    rhs_value(node, source).map(def_to_expr)
}

/// The bound name of one `formal_parameters` child for
/// [`FunctionGraph::params`]: plain identifiers, `name = default`
/// bindings, `...rest`, and TypeScript `x: T`/`x?: T` wrappers;
/// `None` for destructured patterns and anything unrecognized (the
/// caller records a `<paramN>` placeholder so positional alignment is
/// preserved).
fn param_name(param: Node, source: &str) -> Option<String> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match param.kind() {
        "identifier" => Some(node_text(&param, source).to_string()),
        "assignment_pattern" => param
            .child_by_field_name("left")
            .and_then(|l| param_name(l, source)),
        "rest_pattern" => param
            .named_children(&mut param.walk())
            .find(|c| c.kind() == "identifier")
            .map(|c| node_text(&c, source).to_string()),
        "required_parameter" | "optional_parameter" => param
            .child_by_field_name("pattern")
            .or_else(|| param.child_by_field_name("name"))
            .and_then(|p| param_name(p, source)),
        _ => None,
    }
}

/// The `::`-joined names of enclosing function-like and class/module
/// scopes for a function-like node — the `container` half of the
/// entity suffix used by `FunctionCalls`/`Symbol::container` (e.g.
/// `K::method`, `K::method::inner`). Mirrors the scope stack
/// [`crate::js::collect_functions`] builds for call sites.
fn scope_qualifier(func: Node, source: &str) -> Option<String> {
    let mut scopes = Vec::new();
    let mut cur = func.parent();
    while let Some(n) = cur {
        if is_function_like(n.kind()) {
            scopes.push(function_name(&n, source));
        } else {
            let scope = match n.kind() {
                "class_declaration"
                | "class"
                | "abstract_class_declaration"
                | "interface_declaration" => declared_name(&n, source).map(str::to_string),
                "internal_module" | "module" => n.child_by_field_name("name").map(|nm| {
                    node_text(&nm, source)
                        .trim()
                        .trim_matches(|c| c == '"' || c == '\'')
                        .to_string()
                }),
                _ => None,
            };
            if let Some(s) = scope.filter(|s| !s.is_empty()) {
                scopes.push(s);
            }
        }
        cur = n.parent();
    }
    scopes.reverse();
    if scopes.is_empty() {
        None
    } else {
        Some(scopes.join("::"))
    }
}

/// Build a [`CallRecord`] for a `call_expression` node. A
/// `member_expression` callee (`a.f(...)`, `this.m(...)`) is a method
/// call whose receiver is summarized separately; every other callee
/// form is a path call. Parentheses and TypeScript wrappers unwrap
/// first. Arguments keep positional alignment: unsummarizable
/// arguments record `None`.
fn call_record(node: Node, source: &str) -> Option<CallRecord> {
    let func = unwrap_value(node.child_by_field_name("function")?);
    let method = func.kind() == "member_expression";
    let receiver = if method {
        func.child_by_field_name("object")
            .and_then(|o| expr_summary(o, source))
    } else {
        None
    };
    let mut args = Vec::new();
    if let Some(arglist) = node.child_by_field_name("arguments") {
        for arg in arglist.named_children(&mut arglist.walk()) {
            args.push(expr_summary(arg, source));
        }
    }
    Some(CallRecord {
        callee: node_text(&func, source).to_string(),
        method,
        receiver,
        args,
        pos: pos_of(&node),
    })
}

/// Build a [`CallRecord`] for a `new_expression` node (`new F(...)`).
/// The constructor is the callee; there is no receiver and `method` is
/// `false`. Arguments keep positional alignment like [`call_record`].
/// Recorded so constructor call sites contribute `call_context` sinks
/// for taint analysis and complete call-site evidence; `rhs_is_call`
/// stays `false` for `new` so interprocedural summaries never seed a
/// `new` result from a plain function's return constant.
fn new_record(node: Node, source: &str) -> Option<CallRecord> {
    let ctor = unwrap_value(node.child_by_field_name("constructor")?);
    let mut args = Vec::new();
    if let Some(arglist) = node.child_by_field_name("arguments") {
        for arg in arglist.named_children(&mut arglist.walk()) {
            args.push(expr_summary(arg, source));
        }
    }
    Some(CallRecord {
        callee: node_text(&ctor, source).to_string(),
        method: false,
        receiver: None,
        args,
        pos: pos_of(&node),
    })
}

/// Collect [`CallRecord`]s from an expression subtree: every
/// `call_expression` and `new_expression` node contributes one record,
/// and the walk descends into it so nested calls (arguments,
/// receivers, constructors) are recorded separately. Traversal scope
/// rules mirror [`collect_uses`]: nested function-likes lower to their
/// own graphs, class bodies and type positions are skipped.
fn collect_calls(node: Node, source: &str, out: &mut Vec<CallRecord>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "call_expression" => {
            if let Some(rec) = call_record(node, source) {
                out.push(rec);
            }
        }
        "new_expression" => {
            if let Some(rec) = new_record(node, source) {
                out.push(rec);
            }
        }
        k if is_function_like(k) => return,
        "class_body"
        | "class_static_block"
        | "method_definition"
        | "field_definition"
        | "public_field_definition"
        | "type_annotation"
        | "type_arguments"
        | "type_parameters"
        | "implements_clause"
        | "extends_type_clause"
        | "type_predicate_annotation"
        | "asserts_annotation"
        | "interface_body"
        | "enum_body"
        | "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_calls(child, source, out);
    }
}

/// `-x`/`!x`/`+x` summaries: integer-literal negation stays a
/// [`DefValue::Const`] fast path; general operands become
/// [`DefValue::Expr`] trees evaluated during constant propagation.
fn unary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    if let Some(v) = unary_int(node, source) {
        return Some(v);
    }
    let op = node.child_by_field_name("operator")?;
    let arg = node.child_by_field_name("argument")?;
    let op_text = node_text(&op, source);
    let unop = match op_text {
        "-" => UnOp::Neg,
        "!" => UnOp::Not,
        "+" => return rhs_value(arg, source),
        _ => return None,
    };
    Some(DefValue::Expr(Expr::Unary {
        op: unop,
        expr: Box::new(def_to_expr(rhs_value(arg, source)?)),
    }))
}

/// `-<int>` / `+<int>` in `unary_expression` position.
fn unary_int(node: Node, source: &str) -> Option<DefValue> {
    let op = node.child_by_field_name("operator")?;
    let arg = node.child_by_field_name("argument")?;
    let sign: i64 = match node_text(&op, source) {
        "-" => -1,
        "+" => 1,
        _ => return None,
    };
    let inner = if arg.kind() == "parenthesized_expression" {
        arg.named_children(&mut arg.walk()).next()?
    } else {
        arg
    };
    if inner.kind() != "number" {
        return None;
    }
    js_int(node_text(&inner, source)).map(|i| DefValue::Const(ConstValue::Int(sign * i)))
}

/// Parse a JavaScript `number` literal as `i64`: decimal, `0x`/`0b`/
/// `0o` radixes, `_` separators. Floats (`.`, `e`), bigints (`n`),
/// and out-of-range values return `None`.
fn js_int(text: &str) -> Option<i64> {
    let t = text.replace('_', "");
    if t.ends_with('n') {
        return None;
    }
    let (radix, digits) = if let Some(h) = t.strip_prefix("0x") {
        (16, h)
    } else if let Some(b) = t.strip_prefix("0b") {
        (2, b)
    } else if let Some(o) = t.strip_prefix("0o") {
        (8, o)
    } else {
        (10, t.as_str())
    };
    if digits.contains(['.', 'e', 'E']) {
        return None;
    }
    i64::from_str_radix(digits, radix).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::dataflow::{dead_stores, reaching_definitions};

    fn parse_str(src: &str) -> JsFile {
        JsFile::parse_str(PathBuf::from("t.js"), src.to_string())
    }

    fn graph_for<'a>(graphs: &'a [FunctionGraph], name: &str) -> &'a FunctionGraph {
        graphs
            .iter()
            .find(|g| g.name == name)
            .unwrap_or_else(|| panic!("no function named {name}"))
    }

    fn all_uses(g: &FunctionGraph) -> Vec<&str> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect()
    }

    fn all_defs(g: &FunctionGraph) -> Vec<&str> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter().map(|d| d.variable.as_str()))
            .collect()
    }

    #[test]
    fn extracts_graphs_for_functions_and_arrows() {
        let f = parse_str(
            "function foo() { bar(); }\nconst g = (x) => x + 1;\n\
             class K { m() { baz(); } }\n",
        );
        let graphs = function_graphs(&f);
        for name in ["foo", "g", "m"] {
            assert!(graphs.iter().any(|g| g.name == name), "missing {name}");
        }
        for g in &graphs {
            for b in &g.blocks {
                for &s in &b.successors {
                    assert!(s < g.blocks.len());
                }
            }
        }
    }

    #[test]
    fn params_and_defaults_become_entry_defs() {
        let f = parse_str(
            "function f(a, b = g(), ...rest) { return a; }\n\
             const h = (x) => x;\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "b", "rest"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        let uses = all_uses(g);
        assert!(uses.contains(&"g"), "default value use missing");
        let h = graph_for(&graphs, "h");
        assert!(all_defs(h).contains(&"x"));
    }

    #[test]
    fn declarations_assignments_and_updates() {
        let f = parse_str(
            "function f() {\n\
             \tconst {a, b: c} = obj;\n\
             \tlet [p, q] = arr;\n\
             \ta = c + p;\n\
             \tq += 1;\n\
             \tq++;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "c", "p", "q"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        let uses = all_uses(g);
        for v in ["obj", "arr", "c", "p", "q"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
    }

    #[test]
    fn property_names_and_this_are_not_uses() {
        let f = parse_str(
            "function f(o) {\n\
             \to.m(1);\n\
             \tthis.x = o.field;\n\
             \tconst s = {k: o.v};\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        assert!(uses.contains(&"o"));
        assert!(!uses.contains(&"m"));
        assert!(!uses.contains(&"field"));
        assert!(!uses.contains(&"x"));
        assert!(!uses.contains(&"this"));
        assert!(!uses.contains(&"k"));
        // shorthand `{v}`-style reads do count; here `v` is a property
        // value so `o` covers it.
    }

    #[test]
    fn shorthand_property_is_a_use() {
        let f = parse_str("function f() { const v = 1; const o = {v}; return o; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        assert!(uses.contains(&"v"), "uses: {uses:?}");
    }

    #[test]
    fn if_else_produces_join_block() {
        let f = parse_str(
            "function f(x) {\n\
             \tif (x > 0) {\n\
             \t\treturn 1;\n\
             \t} else if (x < 0) {\n\
             \t\treturn -1;\n\
             \t}\n\
             \treturn 0;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
        let cond_uses: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter())
            .filter(|u| u.variable == "x")
            .collect();
        assert!(cond_uses.len() >= 2);
    }

    #[test]
    fn for_loops_have_back_edges() {
        let f = parse_str(
            "function f(xs) {\n\
             \tlet sum = 0;\n\
             \tfor (let i = 0; i < 3; i++) {\n\
             \t\tsum += i;\n\
             \t}\n\
             \tfor (const v of xs) {\n\
             \t\tsum += v;\n\
             \t}\n\
             \tfor (const k in xs) {\n\
             \t\tsum += k.length;\n\
             \t}\n\
             \treturn sum;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["sum", "i", "v", "k"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        // Back edges exist.
        assert!(g
            .blocks
            .iter()
            .any(|b| b.successors.iter().any(|&s| s <= b.id)));
        assert!(!reaching_definitions(g).is_empty());
    }

    #[test]
    fn while_do_while_generate_cycles() {
        let f = parse_str(
            "function f(n) {\n\
             \twhile (n > 0) { n--; }\n\
             \tdo { n++; } while (n < 10);\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert!(g
            .blocks
            .iter()
            .any(|b| b.successors.iter().any(|&s| s <= b.id)));
        let defs = all_defs(g);
        assert!(defs.contains(&"n"));
    }

    #[test]
    fn switch_fallthrough_and_break() {
        let f = parse_str(
            "function f(x) {\n\
             \tswitch (x) {\n\
             \tcase 1:\n\
             \t\ta = 1;\n\
             \tcase 2:\n\
             \t\tb = a;\n\
             \t\tbreak;\n\
             \tdefault:\n\
             \t\tc = 0;\n\
             \t}\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let results = reaching_definitions(g);
        // `a = 1` (fallthrough from case 1) reaches the `a` use in case 2.
        let reach = results
            .iter()
            .find(|r| r.variable == "a" && r.use_pos.row == 5)
            .expect("use of a in `b = a`");
        assert!(
            reach.reaching.iter().any(|d| d.pos.row == 3),
            "fallthrough should carry a's def: {reach:?}"
        );
    }

    #[test]
    fn try_catch_finally_paths() {
        let f = parse_str(
            "function f() {\n\
             \ttry {\n\
             \t\ta = risky();\n\
             \t} catch (e) {\n\
             \t\tb = e;\n\
             \t} finally {\n\
             \t\tc = done();\n\
             \t}\n\
             \td = after();\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "e", "b", "c", "d"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        let uses = all_uses(g);
        for v in ["risky", "e", "done", "after"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
        assert!(!reaching_definitions(g).is_empty());
    }

    #[test]
    fn labeled_break_exits_enclosing_loop() {
        let f = parse_str(
            "function f() {\n\
             \tlet x = 0;\n\
             \tOuter: for (;;) {\n\
             \t\tfor (;;) {\n\
             \t\t\tx = 1;\n\
             \t\t\tbreak Outer;\n\
             \t\t}\n\
             \t\tx = 2;\n\
             \t}\n\
             \ty = x;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `y = x` use should be reached by `x = 1` only (break Outer
        // exits both loops).
        let results = reaching_definitions(g);
        let reach = results
            .iter()
            .find(|r| r.variable == "x" && r.use_pos.row == 9)
            .expect("use of x in `y = x`");
        let rows: Vec<usize> = reach.reaching.iter().map(|d| d.pos.row).collect();
        assert!(rows.contains(&4), "labeled break path: {rows:?}");
        assert!(!rows.contains(&7), "x = 2 unreachable: {rows:?}");
    }

    #[test]
    fn nested_functions_get_separate_graphs() {
        let f = parse_str(
            "function outer() {\n\
             \tfunction inner() { h(); }\n\
             \tconst arrow = () => { i(); };\n\
             \tinner();\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        assert!(graphs.iter().any(|g| g.name == "inner"));
        assert!(graphs.iter().any(|g| g.name == "arrow"));
        let outer = graph_for(&graphs, "outer");
        let uses = all_uses(outer);
        // `h`/`i` are free variables of the nested functions: capture
        // uses of outer.
        assert!(uses.contains(&"h"));
        assert!(uses.contains(&"i"));
        assert!(uses.contains(&"inner"));
        // `inner` declaration binds a def in outer.
        assert!(all_defs(outer).contains(&"inner"));
    }

    #[test]
    fn nested_function_captures_mark_outer_vars_used() {
        let f = parse_str(
            "function outer() {\n\
             \tconst x = 1;\n\
             \tconst g = () => x + y;\n\
             \treturn g;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let outer = graph_for(&graphs, "outer");
        let uses = all_uses(outer);
        // `x`/`y` are free variables of the arrow: capture uses of
        // outer, so `x`'s definition is not dead.
        assert!(uses.contains(&"x"), "uses: {uses:?}");
        assert!(uses.contains(&"y"), "uses: {uses:?}");
        assert!(dead_stores(outer).is_empty());
    }

    #[test]
    fn class_method_and_field_captures() {
        let f = parse_str(
            "function outer() {\n\
             \tconst x = 1;\n\
             \tconst z = 2;\n\
             \tclass C {\n\
             \t\tm() { return x; }\n\
             \t\tfield = z;\n\
             \t}\n\
             \treturn C;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let outer = graph_for(&graphs, "outer");
        let uses = all_uses(outer);
        assert!(uses.contains(&"x"), "method capture missing: {uses:?}");
        assert!(uses.contains(&"z"), "field init use missing: {uses:?}");
    }

    #[test]
    fn dead_stores_on_js_cfg() {
        let f = parse_str("function f() { let x = 1; let y = 2; return y; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let stores = dead_stores(g);
        assert_eq!(stores.len(), 1);
        assert_eq!(stores[0].variable, "x");
    }

    #[test]
    fn await_ternary_template_uses() {
        let f = parse_str(
            "async function f(c) {\n\
             \tconst v = c ? await g() : h();\n\
             \treturn `val ${v}`;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        for v in ["c", "g", "h", "v"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
    }

    #[test]
    fn constant_values_recorded_and_propagated() {
        use strata_core::dataflow::constant_propagation;
        let f = parse_str(
            "function f() {\n\
            \tconst x = 5;\n\
            \tlet y = x;\n\
            \tlet z = x + 1;\n\
            \tlet n = -3;\n\
            \treturn x + y + z + n;\n\
            }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        // Definition summaries: literals and bare-identifier copies.
        let def_value = |var: &str| {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == var)
                .and_then(|d| d.value.clone())
        };
        assert_eq!(def_value("x"), Some(DefValue::Const(ConstValue::Int(5))));
        assert_eq!(def_value("y"), Some(DefValue::Var("x".into())));
        assert!(matches!(def_value("z"), Some(DefValue::Expr(_))));
        assert_eq!(def_value("n"), Some(DefValue::Const(ConstValue::Int(-3))));

        // Uses in `return`: x and y see Const(5), n sees Const(-3);
        // z is `x + 1` = 6 via expression evaluation.
        let facts = constant_propagation(g);
        let by_var: std::collections::HashMap<&str, &ConstValue> = facts
            .iter()
            .map(|f| (f.variable.as_str(), &f.value))
            .collect();
        assert_eq!(by_var.len(), 4);
        assert_eq!(by_var["x"], &ConstValue::Int(5));
        assert_eq!(by_var["y"], &ConstValue::Int(5));
        assert_eq!(by_var["n"], &ConstValue::Int(-3));
        assert_eq!(by_var["z"], &ConstValue::Int(6));
    }

    /// `null` and `undefined` lower to distinct null-ish
    /// `ConstValue`s so `null-analysis` can prove definitely-null uses
    /// and summaries can tell the literals apart (roadmap 2D/D6 item
    /// 4). TypeScript shares this lowering.
    #[test]
    fn null_and_undefined_record_distinct_values() {
        let f = parse_str(
            "function f() {\n\
            \tconst x = null;\n\
            \tlet y = undefined;\n\
            \treturn x;\n\
            }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let def_value = |var: &str| {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == var)
                .and_then(|d| d.value.clone())
        };
        assert_eq!(def_value("x"), Some(DefValue::Const(ConstValue::Null)));
        assert_eq!(def_value("y"), Some(DefValue::Const(ConstValue::Undefined)));
    }

    /// Compound expressions in read positions (declaration RHS,
    /// conditions, call arguments, return values) are recorded as
    /// `ExprUse`s, and `available_expressions` reports per-site
    /// availability: the first computation of `a + b` is not
    /// available, later reads are.
    #[test]
    fn records_compound_expression_uses() {
        use strata_core::dataflow::{available_expressions, BinOp, Expr};

        let f = parse_str(
            "function f(a, b) {\n\
            \tlet s = a + b;\n\
            \tif (a + b > 0) { g(a + b); }\n\
            \treturn h(a * b);\n\
            }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let add = || Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("a".into())),
            rhs: Box::new(Expr::Var("b".into())),
        };
        let mul = || Expr::Binary {
            op: BinOp::Mul,
            lhs: Box::new(Expr::Var("a".into())),
            rhs: Box::new(Expr::Var("b".into())),
        };

        // Raw CFG: `a + b` is recorded at the declaration RHS, inside
        // the `>` condition, and as the `g(...)` argument; `a * b`
        // at the `h(...)` argument.
        let recorded: Vec<&Expr> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.expr_uses.iter().map(|u| &u.expr))
            .collect();
        assert_eq!(recorded.iter().filter(|e| ***e == add()).count(), 3);
        assert!(recorded.iter().any(|e| **e == mul()));

        // Analysis: the declaration RHS computes `a + b` (not yet
        // available there); the condition and call-argument reads
        // reuse it; `a * b` is never available.
        let results = available_expressions(g);
        let uses: Vec<_> = results.iter().flat_map(|b| b.expr_uses.iter()).collect();
        let add_uses: Vec<_> = uses.iter().filter(|u| u.expr == add()).collect();
        assert_eq!(add_uses.len(), 3);
        assert_eq!(
            add_uses.iter().filter(|u| u.available).count(),
            2,
            "condition and call-arg reads should see a + b as available"
        );
        assert!(uses.iter().any(|u| u.expr == mul() && !u.available));
    }

    /// `if`/`while`/`for(;;)`/`do-while` conditions record
    /// [`BranchGuard`]s on their outgoing edges; `branch_pruning`
    /// reports the statically-false ones.
    #[test]
    fn records_branch_guards_and_prunes_dead_edges() {
        use strata_core::dataflow::branch_pruning;

        let f = parse_str(
            "function f(x) {\n\
             \x20 const flag = false;\n\
             \x20 let n = 0;\n\
             \x20 if (flag) { n = 1; }\n\
             \x20 while (flag) { n = 2; }\n\
             \x20 for (let i = 0; i < 3; i++) { n += i; }\n\
             \x20 do { n++; } while (flag);\n\
             \x20 if (x === 5) { n = 3; }\n\
             \x20 return n;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let guards: Vec<Expr> = g.branches.iter().map(|b| b.guard.clone()).collect();
        let is_flag = |e: &Expr| matches!(e, Expr::Var(v) if v == "flag");
        let is_not_flag = |e: &Expr| matches!(e, Expr::Unary { op: UnOp::Not, expr } if matches!(**expr, Expr::Var(ref v) if v == "flag"));
        assert!(guards.iter().any(&is_flag));
        assert!(guards.iter().any(&is_not_flag));
        // The `i < 3` for-condition and `x === 5` also record guards.
        assert!(guards.iter().any(|e| matches!(e, Expr::Binary { .. })));

        let dead = branch_pruning(g);
        assert!(!dead.is_empty());
        assert!(dead.iter().all(|d| is_flag(&d.guard)));
    }

    /// `x = c ? a : b` / `let x = c ? a : b` lower to real branches:
    /// each arm binds the target with its own `DefValue`, so interval
    /// analysis sees `[1, 2]` at later uses instead of `Top`. Parenthesized
    /// and TS-wrapped ternaries (`(c ? ..)`, `x as T ? ..`) unwrap too.
    #[test]
    fn ternary_binds_per_arm_values() {
        use strata_core::dataflow::interval_analysis;

        let f = parse_str(
            "function f(c) {\n\
             \x20 let x = c ? 1 : 2;\n\
             \x20 const y = (c ? 10 : 20);\n\
             \x20 var z;\n\
             \x20 z = c ? x : y;\n\
             \x20 return z;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        for var in ["x", "y", "z"] {
            // `var z;` also binds a valueless declaration def, so
            // count only the per-arm defs carrying `DefValue`s.
            let valued: Vec<_> = g
                .blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .filter(|d| d.variable == var && d.value.is_some())
                .collect();
            assert_eq!(valued.len(), 2, "{var}: one valued def per arm");
        }

        let facts = interval_analysis(g);
        let fact = |var: &str| {
            facts
                .iter()
                .find(|f| f.variable == var)
                .unwrap_or_else(|| panic!("no interval fact for {var}"))
        };
        assert_eq!((fact("x").lo, fact("x").hi), (Some(1), Some(2)));
        assert_eq!((fact("y").lo, fact("y").hi), (Some(10), Some(20)));
        // `z = c ? x : y` hulls the arm intervals: [1, 20].
        assert_eq!((fact("z").lo, fact("z").hi), (Some(1), Some(20)));
    }

    /// Non-identifier targets and augmented assignments keep the
    /// flat lowering (no arm split).
    #[test]
    fn ternary_stays_flat_for_non_identifier_targets() {
        let f = parse_str(
            "function f(c, d) {\n\
             \x20 d[0] = c ? 1 : 2;\n\
             \x20 let x = 0;\n\
             \x20 x += c ? 1 : 2;\n\
             \x20 return x;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .filter(|d| d.variable == "x")
                .count(),
            2
        );
    }
    fn all_returns(g: &FunctionGraph) -> Vec<&ReturnValue> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.returns.iter())
            .collect()
    }

    fn all_calls(g: &FunctionGraph) -> Vec<&CallRecord> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.calls.iter())
            .collect()
    }

    #[test]
    fn params_qualifier_and_calls_recorded() {
        let f = parse_str(
            "function add(a, b = 2, ...rest) { return a + b; }\n\
             class K {\n\tstatic make() { return new K(); }\n\tm(x) { return this.n + x; }\n}\n\
             function outer() { const h = () => add(1, 2); return h(); }\n",
        );
        let graphs = function_graphs(&f);

        let add = graph_for(&graphs, "add");
        assert_eq!(add.params, vec!["a", "b", "rest"]);
        assert_eq!(add.qualifier, None);

        let make = graph_for(&graphs, "make");
        assert_eq!(make.qualifier.as_deref(), Some("K::make"));

        let m = graph_for(&graphs, "m");
        assert_eq!(m.qualifier.as_deref(), Some("K::m"));
        assert_eq!(m.params, vec!["x"]);

        // The arrow inherits the enclosing function's container.
        let h = graphs.iter().find(|g| g.name == "h").expect("arrow graph");
        assert_eq!(h.qualifier.as_deref(), Some("outer::h"));
        assert_eq!(h.params, Vec::<String>::new());

        let outer = graph_for(&graphs, "outer");
        let calls = all_calls(outer);
        // `add(1, 2)` inside the arrow stays in the arrow's graph;
        // `h()` is outer's only call.
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].callee, "h");
        let h_calls = all_calls(h);
        assert_eq!(h_calls.len(), 1);
        assert_eq!(h_calls[0].callee, "add");
        assert_eq!(h_calls[0].args.len(), 2);
    }

    #[test]
    fn member_call_records_receiver_and_returns() {
        let f = parse_str(
            "class K {\n\tm(a) { return a + 1; }\n}\n\
             function f(k, x) { return k.m(x); }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let calls = all_calls(g);
        assert_eq!(calls.len(), 1);
        assert!(calls[0].method);
        assert_eq!(calls[0].callee, "k.m");
        assert!(matches!(
            calls[0].receiver,
            Some(Expr::Var(ref v)) if v == "k"
        ));
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Var(ref v)) if v == "x"
        ));

        let rets = all_returns(g);
        assert_eq!(rets.len(), 1);
        assert!(!rets[0].unit);
        // `k.m(x)` is unsummarizable as a value.
        assert!(rets[0].expr.is_none());

        let m_rets = all_returns(graph_for(&graphs, "m"));
        assert_eq!(m_rets.len(), 1);
        assert!(matches!(m_rets[0].expr, Some(Expr::Binary { .. })));
    }

    #[test]
    fn new_expression_records_call_record() {
        let f = parse_str(
            "class K {\n\tconstructor(x) { this.x = x; }\n}\n\
             function f(t) { const o = new K(t); return o; }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let calls = all_calls(g);
        assert_eq!(calls.len(), 1);
        assert!(!calls[0].method);
        assert_eq!(calls[0].callee, "K");
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Var(ref v)) if v == "t"
        ));

        // `new K(t)` is not a bare call for `rhs_is_call`: the
        // constructor result must not be seeded from `K`'s return
        // constant by the interprocedural consumer.
        let def = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .find(|d| d.variable == "o")
            .expect("const o def");
        assert!(!def.rhs_is_call);
    }

    #[test]
    fn arrow_expression_body_is_a_return() {
        let f = parse_str("const inc = (x) => x + 1;\nconst bare = () => {};\n");
        let graphs = function_graphs(&f);

        let inc = graph_for(&graphs, "inc");
        let rets = all_returns(inc);
        assert_eq!(rets.len(), 1);
        assert!(!rets[0].unit);
        assert!(matches!(rets[0].expr, Some(Expr::Binary { .. })));

        let bare = graph_for(&graphs, "bare");
        // `() => {}` has a statement_block body with no returns.
        assert!(all_returns(bare).is_empty());
    }

    #[test]
    fn destructured_params_get_placeholders() {
        let f = parse_str("function f({a, b}, [x], c = 1) { return c; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.params, vec!["<param0>", "<param1>", "c"]);
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str("function f() { return 1; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.function_id.as_deref(), Some("function:t.js::f"));
    }

    /// `try`/`catch` records its exception edge as an `error_edge`
    /// (capability X9 producers; covers TS via the shared lowering).
    #[test]
    fn try_catch_records_error_edges() {
        let f = parse_str(
            "function f() {\n    try {\n        g();\n    } catch (e) {\n        h();\n    }\n}",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.error_edges.len(), 1);
        let handler = g
            .blocks
            .iter()
            .find(|b| {
                b.statements
                    .iter()
                    .any(|s| s.uses.iter().any(|u| u.variable == "h"))
            })
            .expect("handler block");
        assert_eq!(g.error_edges[0].to, handler.id);
    }

    #[test]
    fn for_clause_records_induction_bounds() {
        let f = parse_str(
            "function f(n) {\n\tlet s = 0;\n\tfor (let i = 0; i < n; i++) {\n\t\ts += i;\n\t}\n\treturn s;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert_eq!(ind.var, "i");
        assert!(!ind.inclusive);
        assert!(matches!(ind.start, Some(Expr::Const(ConstValue::Int(0)))));
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));
        let r = ind.region.expect("induction records region ids");
        for id in [r.header, r.body, r.latch, r.exit] {
            assert!(id < g.blocks.len(), "region id {id} out of range");
        }
    }

    #[test]
    fn for_clause_step_and_bound_forms() {
        for (src, inclusive) in [
            (
                "function f(n) {\n\tfor (var i = 0; i <= n; i += 2) {\n\t\tg(i);\n\t}\n}\n",
                true,
            ),
            (
                "function f(n) {\n\tfor (i = 0; i < n; i = i + 3) {\n\t\tg(i);\n\t}\n}\n",
                false,
            ),
            (
                "function f(n) {\n\tfor (i = 0; i < n; ++i) {\n\t\tg(i);\n\t}\n}\n",
                false,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            assert_eq!(g.inductions[0].inclusive, inclusive, "src: {src}");
        }
    }

    #[test]
    fn for_clause_descending_records_induction_bounds() {
        // `for (i = n; i > 0; i--)` — descending toward the bound;
        // `--`, `-= k`, and `i = i - k` steps all record.
        for (src, inclusive) in [
            (
                "function f(n) {\n\tfor (i = n; i > 0; i--) {\n\t\tg(i);\n\t}\n}\n",
                false,
            ),
            (
                "function f(n) {\n\tfor (let i = n; i >= 0; i -= 2) {\n\t\tg(i);\n\t}\n}\n",
                true,
            ),
            (
                "function f(n) {\n\tfor (i = n; i > 0; i = i - 1) {\n\t\tg(i);\n\t}\n}\n",
                false,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert!(ind.descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
        }
    }

    #[test]
    fn for_clause_flipped_comparison_records_induction() {
        // `n > i` ≡ `i < n` (ascending); `0 <= i` ≡ `i >= 0`
        // (descending) — the variable may sit on either side.
        for (src, descending, inclusive) in [
            (
                "function f(n) {\n\tfor (i = 0; n > i; i++) {\n\t\tg(i);\n\t}\n}\n",
                false,
                false,
            ),
            (
                "function f(n) {\n\tfor (i = n; 0 <= i; i--) {\n\t\tg(i);\n\t}\n}\n",
                true,
                true,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert_eq!(ind.var, "i", "src: {src}");
            assert_eq!(ind.descending, descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
        }
    }

    #[test]
    fn while_induction_records_bounds() {
        // `while (i < n) { g(i); i++; }` — ascending; `i--` under
        // `i > 0` records descending. `++`, `+= k`, `= i + k`,
        // `--`, `-= k`, `= i - k` steps all record. Covers TS via
        // the shared builder.
        for (src, descending, inclusive) in [
            (
                "function f(n) {\n\tlet i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti++;\n\t}\n\treturn i;\n}\n",
                false,
                false,
            ),
            (
                "function f(n) {\n\tlet i = 0;\n\twhile (i <= n) {\n\t\tg(i);\n\t\ti += 2;\n\t}\n\treturn i;\n}\n",
                false,
                true,
            ),
            (
                "function f(n) {\n\tlet i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti = i + 3;\n\t}\n\treturn i;\n}\n",
                false,
                false,
            ),
            (
                "function f(n) {\n\tlet i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti--;\n\t}\n\treturn i;\n}\n",
                true,
                false,
            ),
            (
                "function f(n) {\n\tlet i = n;\n\twhile (i >= 0) {\n\t\tg(i);\n\t\ti -= 2;\n\t}\n\treturn i;\n}\n",
                true,
                true,
            ),
            (
                "function f(n) {\n\tlet i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti = i - 1;\n\t}\n\treturn i;\n}\n",
                true,
                false,
            ),
            // Flipped: `n > i` ≡ `i < n` (ascending).
            (
                "function f(n) {\n\tlet i = 0;\n\twhile (n > i) {\n\t\tg(i);\n\t\ti++;\n\t}\n\treturn i;\n}\n",
                false,
                false,
            ),
            // Flipped: `0 < i` ≡ `i > 0` (descending).
            (
                "function f(n) {\n\tlet i = n;\n\twhile (0 < i) {\n\t\tg(i);\n\t\ti--;\n\t}\n\treturn i;\n}\n",
                true,
                false,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert_eq!(ind.var, "i", "src: {src}");
            assert_eq!(ind.descending, descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
            let r = ind.region.expect("region ids");
            for id in [r.header, r.body, r.latch, r.exit] {
                assert!(id < g.blocks.len(), "region id {id} out of range");
            }
        }
    }

    #[test]
    fn while_induction_rejects_unmodeled_shapes() {
        for src in [
            // Nonlinear step.
            "function f(n) {\n\tlet i = 1;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti *= 2;\n\t}\n}\n",
            // Descending condition with an ascending step.
            "function f(n) {\n\tlet i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti++;\n\t}\n}\n",
            // `i = k - i` is not a monotone step.
            "function f(n) {\n\tlet i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti = 10 - i;\n\t}\n}\n",
            // A use after the update could observe the post-step
            // value.
            "function f(n) {\n\tlet i = 0;\n\twhile (i < n) {\n\t\ti++;\n\t\tg(i);\n\t}\n}\n",
            // Two updates in the region are not a single step.
            "function f(n) {\n\tlet i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti++;\n\t\ti++;\n\t}\n}\n",
            // Non-constant step.
            "function f(n, k) {\n\tlet i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti += k;\n\t}\n}\n",
            // `!=` is not a range bound.
            "function f(n) {\n\tlet i = 0;\n\twhile (i != n) {\n\t\tg(i);\n\t\ti++;\n\t}\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }

    #[test]
    fn for_clause_rejects_unmodeled_shapes() {
        for src in [
            // A descending condition with an ascending step is not
            // a coherent induction.
            "function f(n) {\n\tfor (i = n; i > 0; i++) {\n\t\tg(i);\n\t}\n}\n",
            // `i = k - i` is not a monotone step.
            "function f(n) {\n\tfor (i = n; i > 0; i = 10 - i) {\n\t\tg(i);\n\t}\n}\n",
            // `!=` condition is not a range bound.
            "function f(n) {\n\tfor (i = 0; i != n; i++) {\n\t\tg(i);\n\t}\n}\n",
            // Flipped comparison with a mismatched step direction.
            "function f(n) {\n\tfor (i = n; n > i; i--) {\n\t\tg(i);\n\t}\n}\n",
            // Non-constant step.
            "function f(n, k) {\n\tfor (i = 0; i < n; i += k) {\n\t\tg(i);\n\t}\n}\n",
            // Comma update is not a single step.
            "function f(n) {\n\tfor (i = 0; i < n; i++, j++) {\n\t\tg(i);\n\t}\n}\n",
            // `for-in`/`for-of` are not clause loops.
            "function f(xs) {\n\tfor (const x of xs) {\n\t\tg(x);\n\t}\n}\n",
            // No update clause.
            "function f(n) {\n\tfor (i = 0; i < n;) {\n\t\tg(i);\n\t}\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }
}
