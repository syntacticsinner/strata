//! Control-flow graph extraction for Go function bodies.
//!
//! Lowers each `function_declaration` and `method_declaration` into a
//! `strata_core::dataflow::FunctionGraph` for data-flow analyses such
//! as reaching definitions and dead-store detection — the Go
//! counterpart of `rust::cfg` and `python::cfg`.
//!
//! # Supported subset
//!
//! - Declarations: `var`/`const` specs (incl. grouped forms) — bound
//!   names are definitions, initializer expressions are uses
//! - Assignments: `=` and op-assign (`+=`, `-=`, ...), `:=` short
//!   declarations, `++`/`--`, sends (`ch <- v`)
//! - Expressions: all expression forms contribute their `identifier`
//!   uses; selector fields, type names, package qualifiers' field
//!   names, labels, and `_` are not variable uses
//! - Control flow: `if`/`else if`/`else` (with initializer), `for`
//!   (3-clause, condition-only, infinite, and `range` forms),
//!   `switch` (expression and type forms), `select`, `go`/`defer`,
//!   `return`, `break`/`continue` (including labeled jumps to an
//!   enclosing labeled `for`/`switch`/`select`), `goto`/labels
//!   (labeled statements get entry blocks; forward gotos resolve
//!   after the body), labeled statements (descended)
//! - Branch guards: `if`/`for cond` conditions that [`rhs_value`]
//!   summarizes record [`BranchGuard`]s on their outgoing edges
//!   (negated on the false edge) for the `branch-pruning` analysis
//! - Function and method receivers/parameters (incl. variadic) are
//!   entry-block definitions
//! - `func_literal` bodies lower to their own `FunctionGraph`s
//!   (named `<func_literal@LINE:COL>`); captured variables appear as
//!   uses with no matching definition in that graph and also count
//!   as uses of the enclosing function
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - `func_literal` bodies are analyzed as separate graphs; their
//!   free variables count as uses of the enclosing function (via the
//!   literal graph's reaching definitions), and the literal's value
//!   flow back to the enclosing scope is not modeled
//! - Type expressions (parameter/result types, `case` type lists,
//!   conversions) are not modeled as uses
//! - `select` is approximated: every case body and the continuation
//!   are reachable from the select head
//! - `switch` case expressions are evaluated in the head block;
//!   expression-switch `fallthrough` edges to the next clause in
//!   source order (a trailing `fallthrough` is invalid Go and falls
//!   back to the join); type-switch aliases bind the same name in
//!   every case (name-only variable identity conflates the per-case
//!   types)
//! - Labeled `break`/`continue` resolve by label name to the enclosing
//!   labeled breakable; labels on non-breakable statements, `continue`
//!   to a labeled `switch`/`select`, and unknown labels fall back to
//!   the innermost breakable/loop binding (all invalid Go)
//! - `goto` kills fallthrough; dead fallthrough lowers into
//!   unreachable orphan blocks (reported by `unreachable-blocks`),
//!   and labels in dead code revive the path only when targeted by
//!   a `goto` (labels inside dead nested blocks may
//!   over-approximate reachability)
//! - Variable identity is by name only (see `core::dataflow`)

use std::collections::{HashMap, HashSet};

use strata_core::dataflow::{
    prune_unreachable_edges, reaching_definitions, BasicBlock, BinOp, BranchGuard, CallRecord,
    ConstValue, DefId, DefValue, Definition, Expr, ExprUse, FunctionGraph, LoopInduction,
    LoopRegion, ReturnValue, SourcePos, Statement, UnOp, VariableUse,
};
use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{node_text, GoFile};
use crate::depth::DepthGuard;

/// Assumptions under which CFGs (and therefore data-flow results) are
/// produced. Attach these to fact-store provenance.
pub const GO_CFG_ASSUMPTIONS: &[&str] = &[
    "func_literal bodies are analyzed as separate graphs whose free variables count as uses of the enclosing function",
    "type expressions are not modeled as uses",
    "select is approximated: every case body and the continuation are reachable",
    "switch case expressions are evaluated in the head block; expression-switch fallthrough edges to the next clause in source order, a trailing fallthrough falls back to the join; type-switch aliases bind the same name in every case",
    "goto, plain labels, and labeled break/continue are modeled; invalid label uses fall back to the innermost breakable/loop",
    "variable identity is by name only",
];

/// Extract a CFG for every function and method declaration in the
/// file, in source order. The graph `name` is the bare declared name.
pub fn function_graphs(file: &GoFile) -> Vec<FunctionGraph> {
    function_graphs_with_variants(file)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Extract CFGs paired with the [`Variant`] constraints implied by the
/// file's build constraints (`//go:build` / `// +build` lines; see
/// [`super::build`]). Go has no per-declaration build gates, so every
/// graph in a file shares the file-level variant; unconstrained files
/// get the agnostic variant.
pub fn function_graphs_with_variants(file: &GoFile) -> Vec<(FunctionGraph, Variant)> {
    let variant = file.build_variant();
    let mut graphs = Vec::new();
    let mut stack = vec![file.tree.root_node()];
    while let Some(node) = stack.pop() {
        if matches!(
            node.kind(),
            "function_declaration" | "method_declaration" | "func_literal"
        ) {
            graphs.push((build_function(&file.source, node), variant.clone()));
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    graphs.reverse();
    for (graph, _) in graphs.iter_mut() {
        prune_unreachable_edges(graph);
        graph.assign_function_id(file.path());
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
    // `func_literal` nodes have no `name` field; name them by
    // position so multiple literals in one file stay distinguishable.
    let name = func
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_else(|| {
            let p = func.start_position();
            format!("<func_literal@{}:{}>", p.row + 1, p.column + 1)
        });

    let mut b = CfgBuilder::new(source);
    let entry = b.new_block();
    b.current = Some(entry);

    // Receiver and parameter names in declaration order — recorded on
    // the graph for interprocedural summaries (2D/D4). Method
    // receivers bind like the first parameter.
    let mut params = Vec::new();
    // Method receiver parameters are entry definitions.
    if let Some(receiver) = func.child_by_field_name("receiver") {
        params.extend(b.param_defs(receiver));
    }
    // Function parameters are entry definitions; type expressions are
    // not modeled as uses.
    if let Some(plist) = func.child_by_field_name("parameters") {
        params.extend(b.param_defs(plist));
    }

    if let Some(body) = func.child_by_field_name("body") {
        collect_goto_targets(body, source, &mut b.goto_targets);
        b.gen_seq(body);
    }
    // Resolve forward gotos now that every label is known.
    let pending = std::mem::take(&mut b.pending_gotos);
    for (from, name) in pending {
        if let Some(&t) = b.labels.get(&name) {
            b.edge(from, t);
        }
    }

    let qualifier = if func.kind() == "method_declaration" {
        func.child_by_field_name("receiver")
            .and_then(|r| receiver_base_type(r, source))
            .map(|ty| format!("{ty}::{name}"))
    } else {
        None
    };
    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        params,
        qualifier,
        receiver_param: func.kind() == "method_declaration",
        branches: b.branches,
        // Go error handling is value-based (`if err != nil`), not
        // exceptional edges — X9 slice records nothing here.
        error_edges: Vec::new(),
        // Go range loops are value iterations, not recognized
        // induction bounds; C-style `for i := a; i < b; i++`
        // clauses are recorded by `gen_for_clause` (X10 slice).
        inductions: b.inductions,
        // Go has no refutable let-patterns — X12 narrowing slice
        // records nothing here.
        variant_refinements: Vec::new(),
        // Go has no exceptional propagation exits — X9 records
        // nothing here.
        propagation_exits: Default::default(),
        function_id: None,
        deferred: func.kind() == "func_literal",
    }
}

/// Base type name of a method receiver's first parameter
/// declaration: `Server` for `(s *Server)` or `(s Server[T])`.
/// Mirrors `go::receiver_type`; `None` for parameterless receivers.
fn receiver_base_type(receiver: Node, source: &str) -> Option<String> {
    let mut cursor = receiver.walk();
    let decl = receiver
        .children(&mut cursor)
        .find(|c| c.kind() == "parameter_declaration")?;
    let ty = decl.child_by_field_name("type")?;
    let text = node_text(&ty, source).trim();
    let base = text
        .trim_start_matches('*')
        .trim_start_matches('[')
        .trim_end_matches(']');
    let base = base.split('[').next().unwrap_or(base).trim();
    if base.is_empty() {
        None
    } else {
        Some(base.to_string())
    }
}

/// Break target for the innermost breakable construct (loop or
/// switch/select).
struct BreakCtx {
    target: usize,
}

/// Continue target for the innermost loop.
struct LoopCtx {
    continue_target: usize,
}

/// Break/continue targets implied by an enclosing labeled breakable
/// statement (`L: for ...`, `L: switch ...`, `L: select ...`).
struct LabelTargets {
    /// Block reached by `break L` (the construct's exit/join).
    break_target: usize,
    /// Block reached by `continue L`; `None` for `switch`/`select`,
    /// which cannot be continued.
    continue_target: Option<usize>,
}

struct CfgBuilder<'a> {
    source: &'a str,
    blocks: Vec<BasicBlock>,
    /// Fallthrough block; `None` means the current path is dead
    /// (ended by `return`/`break`/`continue`).
    current: Option<usize>,
    next_def: usize,
    break_stack: Vec<BreakCtx>,
    loop_stack: Vec<LoopCtx>,
    /// Label name → entry block of the labeled statement.
    labels: HashMap<String, usize>,
    /// `(from_block, label)` gotos whose label was not yet defined.
    pending_gotos: Vec<(usize, String)>,
    /// Labels targeted by some `goto` in the function (pre-scanned so
    /// dead-code labels know whether they revive the path).
    goto_targets: HashSet<String>,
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
    /// Call records gathered while computing a statement's uses,
    /// drained into [`Statement::calls`] by [`Self::emit`].
    pending_calls: Vec<CallRecord>,
    /// Canonical loop-induction bounds recognized at lowering time
    /// (X10 while-style slice — `for i := a; i < b; i++`).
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
            labels: HashMap::new(),
            pending_gotos: Vec::new(),
            goto_targets: HashSet::new(),
            label_targets: HashMap::new(),
            pending_label: None,
            branches: Vec::new(),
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
    /// branch pruning; `None` when [`rhs_value`] cannot express it.
    fn guard_expr(&self, cond: Node) -> Option<Expr> {
        rhs_value(cond, self.source).map(def_to_expr)
    }

    /// Emit the two guarded edges of a condition decision: `from ->
    /// tt` guarded by `cond`, `from -> ft` by its negation. Falls
    /// back to plain edges when the condition cannot be summarized.
    fn cond_edges(&mut self, from: usize, cond: Option<Node>, tt: usize, ft: usize) {
        match cond.and_then(|n| self.guard_expr(n)) {
            Some(g) => {
                self.edge_guarded(from, tt, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(from, ft, &neg);
            }
            None => {
                self.edge(from, tt);
                self.edge(from, ft);
            }
        }
    }

    /// Record the exit/continue targets of a labeled breakable
    /// statement so `break L`/`continue L` inside it resolve to this
    /// construct rather than the innermost one. Called by the
    /// loop/switch/select generators once their target blocks exist;
    /// a no-op unless [`Self::pending_label`] is set.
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
    /// Dead fallthrough does not stop the scan: `goto`/`return` kill
    /// the path, but a later labeled statement can revive it — and
    /// unlowered dead siblings land in unreachable orphan blocks so
    /// `unreachable-blocks` sees post-terminator dead code.
    fn gen_seq(&mut self, container: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut cursor = container.walk();
        for child in container.named_children(&mut cursor) {
            if self.current.is_none() {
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
            "statement_list" | "block" => self.gen_seq(node),
            "short_var_declaration" | "assignment_statement" => self.gen_assign(node),
            "inc_statement" | "dec_statement" => self.gen_inc_dec(node),
            "send_statement" => {
                let uses = self.node_uses(node);
                let expr_uses = self.expr_uses_of(node);
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
            "expression_statement" => self.emit_expr_stmt(node),
            "receive_statement" => self.gen_receive(node),
            "return_statement" => self.gen_return(node),
            "if_statement" => self.gen_if(node),
            "for_statement" => self.gen_for(node),
            "expression_switch_statement" | "type_switch_statement" => self.gen_switch(node),
            "select_statement" => self.gen_select(node),
            "go_statement" | "defer_statement" => self.emit_expr_stmt(node),
            "break_statement" | "continue_statement" => self.gen_jump(node),
            "labeled_statement" => self.gen_labeled(node),
            "goto_statement" => self.gen_goto(node),
            "var_declaration" | "const_declaration" => self.gen_var_const(node),
            // fallthrough, empty statements, and local type
            // declarations have no data-flow effect.
            "fallthrough_statement" | "empty_statement" | "type_declaration" => {}
            _ => self.emit_expr_stmt(node),
        }
    }

    /// Emit uses (+ defs for `:=`-style targets handled elsewhere) of
    /// an expression-ish node into the current block.
    fn emit_expr_stmt(&mut self, node: Node) {
        let uses = self.node_uses(node);
        let expr_uses = self.expr_uses_of(node);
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

    /// `x := e`, `x = e`, `x op= e` over `expression_list` sides.
    /// `reads_target` is true only for op-assign (`+=` etc.), where
    /// the target is read before being written.
    fn gen_assign(&mut self, node: Node) {
        let reads_target = node
            .child_by_field_name("operator")
            .is_some_and(|op| node_text(&op, self.source) != "=");

        let mut uses = Vec::new();
        let mut defs = Vec::new();

        if let Some(right) = node.child_by_field_name("right") {
            uses.extend(self.node_uses(right));
        }
        if let Some(left) = node.child_by_field_name("left") {
            let mut cursor = left.walk();
            for target in left.named_children(&mut cursor) {
                let (u, d) = self.assign_target_parts(target, reads_target);
                uses.extend(u);
                defs.extend(d);
            }
        }
        // `x := <literal|ident>` / `x = <literal|ident>`: record the
        // summarized RHS for constant propagation — a single
        // identifier target with a single-expression RHS only.
        if !reads_target && defs.len() == 1 {
            if let (Some(l), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) {
                if single_identifier(l) {
                    if let Some(expr) = single_expression(r) {
                        defs[0].value = rhs_value(expr, self.source);
                        defs[0].rhs_is_call = is_bare_call(expr);
                    }
                }
            }
        }
        // `i += e` / `i -= e` / ...: op-assign reads and writes the
        // target — record the spelled-out `i <op> e` shape so step
        // recognizers (X10 induction) see it, mirroring the C/JS/Java
        // producers.
        if reads_target && defs.len() == 1 {
            if let (Some(l), Some(op), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("operator"),
                node.child_by_field_name("right"),
            ) {
                if let (Some(name), Some(bop)) = (
                    bound_ident(l, self.source),
                    compound_assign_op(node_text(&op, self.source)),
                ) {
                    if let Some(re) =
                        single_expression(r).and_then(|e| expr_summary(e, self.source))
                    {
                        defs[0].value = Some(DefValue::Expr(Expr::Binary {
                            op: bop,
                            lhs: Box::new(Expr::Var(name)),
                            rhs: Box::new(re),
                        }));
                    }
                }
            }
        }
        self.emit(Statement {
            uses,
            expr_uses: self.expr_uses_of(node),
            defs,

            ..Default::default()
        });
    }

    /// Uses and definitions for one assignment target. Identifiers are
    /// definitions (`:=`/`=`) or use+definition (op-assign); other
    /// target shapes (selector/index) evaluate as uses.
    fn assign_target_parts(
        &mut self,
        node: Node,
        reads_target: bool,
    ) -> (Vec<VariableUse>, Vec<Definition>) {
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
            "blank_identifier" => (Vec::new(), Vec::new()),
            _ => (self.node_uses(node), Vec::new()),
        }
    }

    /// `v := <-ch` / `v = <-ch`: the channel expression is a use; the
    /// optional left side binds definitions.
    fn gen_receive(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        if let Some(right) = node.child_by_field_name("right") {
            uses.extend(self.node_uses(right));
        }
        if let Some(left) = node.child_by_field_name("left") {
            let mut cursor = left.walk();
            for target in left.named_children(&mut cursor) {
                let (u, d) = self.assign_target_parts(target, false);
                uses.extend(u);
                defs.extend(d);
            }
        }
        self.emit(Statement {
            uses,
            expr_uses: self.expr_uses_of(node),
            defs,

            ..Default::default()
        });
    }

    /// `i++` / `i--`: the operand is read and written when it is a
    /// plain identifier; other operand shapes contribute uses only.
    /// The def records `i + 1` / `i - 1` so step recognizers (X10
    /// induction) see the spelled-out update shape.
    fn gen_inc_dec(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "identifier" {
                let name = node_text(&child, self.source).to_string();
                let pos = pos_of(&child);
                uses.push(VariableUse {
                    variable: name.clone(),
                    pos,
                });
                let mut def = self.def(&name, pos);
                def.value = Some(DefValue::Expr(Expr::Binary {
                    op: if node.kind() == "inc_statement" {
                        BinOp::Add
                    } else {
                        BinOp::Sub
                    },
                    lhs: Box::new(Expr::Var(name)),
                    rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                }));
                defs.push(def);
            } else {
                uses.extend(self.node_uses(child));
            }
        }
        self.emit(Statement {
            uses,
            expr_uses: self.expr_uses_of(node),
            defs,

            ..Default::default()
        });
    }

    /// `if [init]; cond { } [else { } | else if ...]`.
    fn gen_if(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        if self.current.is_none() {
            return;
        }

        if let Some(init) = node.child_by_field_name("initializer") {
            self.gen_node(init);
            if self.current.is_none() {
                return;
            }
        }
        // Condition uses are evaluated in the same block as the init.
        let cond_node = node.child_by_field_name("condition");
        if let Some(cond) = cond_node {
            let uses = self.node_uses(cond);
            let expr_uses = self.expr_uses_of(cond);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let then_b = self.new_block();

        let alternative = node.child_by_field_name("alternative");
        let else_b = alternative.map(|_| self.new_block());
        let false_target = else_b.unwrap_or(join);
        self.cond_edges(c, cond_node, then_b, false_target);

        self.current = Some(then_b);
        if let Some(cons) = node.child_by_field_name("consequence") {
            self.gen_seq(cons);
        }
        if let Some(t) = self.current.take() {
            self.edge(t, join);
        }

        if let (Some(eb), Some(alt)) = (else_b, alternative) {
            self.current = Some(eb);
            if alt.kind() == "if_statement" {
                // `else if`: nested if sharing this join via an edge
                // from its own join block.
                self.gen_if(alt);
            } else {
                self.gen_seq(alt);
            }
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
    }

    /// `for` in all its forms: 3-clause (`for init; cond; post`),
    /// condition-only, infinite (`for {}`), and `range`.
    fn gen_for(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        let mut init = None;
        let mut cond = None;
        let mut update = None;
        let mut range = None;
        let mut body = None;
        let mut plain_cond = None;

        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "for_clause" => {
                    init = child.child_by_field_name("initializer");
                    cond = child.child_by_field_name("condition");
                    update = child.child_by_field_name("update");
                }
                "range_clause" => range = Some(child),
                "block" => body = Some(child),
                "comment" => {}
                _ => plain_cond = Some(child),
            }
        }
        if cond.is_none() {
            cond = plain_cond;
        }

        if let Some(rc) = range {
            self.gen_for_range(c, rc, body);
            return;
        }
        self.gen_for_clause(c, init, cond, update, body);
    }

    /// `for init; cond; post { body }`, `for cond {}`, `for {}`.
    fn gen_for_clause(
        &mut self,
        c: usize,
        init: Option<Node>,
        cond: Option<Node>,
        update: Option<Node>,
        body: Option<Node>,
    ) {
        if let Some(init) = init {
            self.current = Some(c);
            self.gen_node(init);
            if self.current.is_none() {
                return;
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
        if let Some(cond) = cond {
            let uses = self.node_uses(cond);
            let expr_uses = self.expr_uses_of(cond);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
            self.cond_edges(cond_b, Some(cond), body_b, done);
        } else {
            // Infinite loop: only `break` reaches `done`.
            self.edge(cond_b, body_b);
        }

        self.current = Some(body_b);
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx { continue_target });
        if let Some(body) = body {
            self.gen_seq(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, continue_target);
        }

        if let (Some(ub), Some(update)) = (update_b, update) {
            self.current = Some(ub);
            self.gen_node(update);
            // The update always runs at the end of an iteration that
            // reaches it; simple statements cannot kill the path.
            self.edge(ub, cond_b);
        }
        self.current = Some(done);

        // X10 while-style slice: `for i := a; i <cmp> b; i++`-shaped
        // clauses record canonical induction bounds. The condition
        // block doubles as region header — the consumer excludes it
        // from refinement since the bound only holds on the body
        // edge, not at the test itself.
        if let Some(mut ind) = for_clause_induction(init, cond, update, self.source) {
            ind.region = Some(LoopRegion {
                header: cond_b,
                body: body_b,
                latch: update_b.unwrap_or(cond_b),
                exit: done,
            });
            self.inductions.push(ind);
        }

        // While-style slice: `for cond { ... step ... }` — no init or
        // update clause; the step lives in the body and the condition
        // block doubles as header and latch.
        if init.is_none() && update.is_none() {
            if let Some(cond) = cond {
                if let Some(ind) = self.while_induction(cond, c, cond_b, body_b, done) {
                    self.inductions.push(ind);
                }
            }
        }
    }

    /// Recognize `for var <cmp> end { ... var <step> k ... }` — the
    /// Go while-style loop (X10). `cond` is the condition expression,
    /// `pre` the pre-header block holding the start definition,
    /// `header`/`body`/`exit` the condition/body/exit block ids
    /// (`header` doubles as latch: `continue` and the back edge both
    /// target it).
    ///
    /// Only `<`/`<=`/`>`/`>=` conditions with the variable on the
    /// left qualify, and the body must contain exactly one
    /// definition of the variable — a constant step toward the
    /// bound (`i++`, `i--`, `i += k`, `i -= k`, `i = i + k`,
    /// `i = i - k`). Anything else stays unmodeled.
    fn while_induction(
        &self,
        cond: Node,
        pre: usize,
        header: usize,
        body: usize,
        exit: usize,
    ) -> Option<LoopInduction> {
        // Condition: `var <cmp> end`, variable on either side —
        // `end > var` flips the comparison. Conditions may arrive
        // wrapped in `expression_list` or `parenthesized_expression`.
        let cond = unwrap_expr(cond);
        if cond.kind() != "binary_expression" {
            return None;
        }
        let (op_text, lhs, rhs) = binary_parts(cond, self.source)?;
        let lhs = unwrap_expr(lhs);
        let rhs = unwrap_expr(rhs);
        // `var <cmp> end` with the variable on either side — `end >
        // var` flips the comparison. When both sides are identifiers,
        // try the left binding first, then the right (`n > i`
        // updates `i`, not `n`).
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
            if let Some(ind) = self.while_induction_for(
                var, end, inclusive, descending, pre, header, body, exit, pos,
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
        // — the condition block doubles as latch, so `bwd(header)`
        // covers every loop-internal block while excluding the
        // pre-header and post-loop code.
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
        // `i + k` ascending; `i--`/`i -= k`/`i = i - k`
        // descending). `i = k - i` is not monotone and never
        // matches.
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

    /// `for [left :=] range right { body }`. The range expression is
    /// evaluated once; loop variables re-bind each iteration.
    fn gen_for_range(&mut self, c: usize, range: Node, body: Option<Node>) {
        let right = range.child_by_field_name("right");
        let left = range.child_by_field_name("left");

        let eval_b = self.new_block();
        let loop_b = self.new_block();
        let body_b = self.new_block();
        let done = self.new_block();

        self.edge(c, eval_b);
        self.current = Some(eval_b);
        if let Some(right) = right {
            let uses = self.node_uses(right);
            let expr_uses = self.expr_uses_of(right);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }
        self.edge(eval_b, loop_b);
        self.edge(loop_b, body_b);
        self.edge(loop_b, done); // range may be empty

        self.current = Some(body_b);
        if let Some(left) = left {
            let mut cursor = left.walk();
            let mut uses = Vec::new();
            let mut defs = Vec::new();
            for target in left.named_children(&mut cursor) {
                let (u, d) = self.assign_target_parts(target, false);
                uses.extend(u);
                defs.extend(d);
            }
            let expr_uses = self.expr_uses_of(left);
            self.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
        }
        self.register_label_targets(done, Some(loop_b));
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: loop_b,
        });
        if let Some(body) = body {
            self.gen_seq(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, loop_b);
        }
        self.current = Some(done);
    }

    /// `switch [init]; tag { case ...: }` and `select { case ...: }`.
    /// Both approximate: the head block holds the tag/communication
    /// uses, every case body is reachable, and a no-match/continuation
    /// edge goes to the join.
    fn gen_switch(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        if let Some(init) = node.child_by_field_name("initializer") {
            self.gen_node(init);
            if self.current.is_none() {
                return;
            }
        }
        let c = self.current.unwrap_or(c);

        let join = self.new_block();
        let head = self.new_block();
        self.edge(c, head);
        self.current = Some(head);

        if let Some(value) = node.child_by_field_name("value") {
            let uses = self.node_uses(value);
            let expr_uses = self.expr_uses_of(value);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }

        // Case value expressions (expression_switch) are evaluated in
        // the head block — an approximation of Go's ordered matching.
        let mut cases = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "expression_case" => {
                    if let Some(value) = child.child_by_field_name("value") {
                        let uses = self.node_uses(value);
                        let expr_uses = self.expr_uses_of(value);
                        if !uses.is_empty()
                            || !expr_uses.is_empty()
                            || !self.pending_calls.is_empty()
                        {
                            self.emit(Statement {
                                uses,
                                expr_uses,
                                defs: vec![],

                                ..Default::default()
                            });
                        }
                    }
                    cases.push(child);
                }
                "type_case" | "default_case" => cases.push(child),
                _ => {}
            }
        }

        // `break` inside a case targets the switch join.
        self.register_label_targets(join, None);
        self.break_stack.push(BreakCtx { target: join });
        // `fallthrough` (expression switches only) transfers control to
        // the next clause in source order: the exiting block edges to
        // the next case body instead of the join. A `fallthrough` on
        // the final clause is invalid Go; it falls back to the join.
        let mut fallthrough_exit = None;
        let allow_fallthrough = node.kind() == "expression_switch_statement";
        for case in cases {
            let cb = self.new_block();
            self.edge(head, cb);
            if let Some(prev) = fallthrough_exit.take() {
                self.edge(prev, cb);
            }
            self.current = Some(cb);
            if node.kind() == "type_switch_statement" {
                // `switch v := x.(type)`: the alias binds in every case.
                if let Some(alias) = node.child_by_field_name("alias") {
                    let mut ac = alias.walk();
                    for target in alias.named_children(&mut ac) {
                        let (u, d) = self.assign_target_parts(target, false);
                        if !u.is_empty() || !d.is_empty() || !self.pending_calls.is_empty() {
                            self.emit(Statement {
                                uses: u,
                                defs: d,
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            self.gen_case_body(case);
            let falls_through = allow_fallthrough && case_falls_through(case);
            if let Some(t) = self.current.take() {
                if falls_through {
                    fallthrough_exit = Some(t);
                } else {
                    self.edge(t, join);
                }
            }
        }
        self.break_stack.pop();
        if let Some(t) = fallthrough_exit.take() {
            self.edge(t, join);
        }
        self.edge(head, join); // no case matched
        self.current = Some(join);
    }

    /// `select { communication_case | default_case }`: same shape as a
    /// switch — head holds channel uses, every case body is reachable.
    fn gen_select(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let head = self.new_block();
        self.edge(c, head);
        self.current = Some(head);

        // Per-case receive bindings (`case v := <-ch:`) bind only when
        // that case is chosen, so their defs go in the case body.
        let mut cases: Vec<(Node, Vec<Node>)> = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "communication_case" => {
                    let mut left_targets = Vec::new();
                    if let Some(comm) = child.child_by_field_name("communication") {
                        if comm.kind() == "receive_statement" {
                            if let Some(right) = comm.child_by_field_name("right") {
                                let uses = self.node_uses(right);
                                let expr_uses = self.expr_uses_of(right);
                                if !uses.is_empty()
                                    || !expr_uses.is_empty()
                                    || !self.pending_calls.is_empty()
                                {
                                    self.emit(Statement {
                                        uses,
                                        expr_uses,
                                        defs: vec![],

                                        ..Default::default()
                                    });
                                }
                            }
                            if let Some(left) = comm.child_by_field_name("left") {
                                let mut lc = left.walk();
                                for t in left.named_children(&mut lc) {
                                    left_targets.push(t);
                                }
                            }
                        } else {
                            // send_statement: channel and value uses.
                            let uses = self.node_uses(comm);
                            let expr_uses = self.expr_uses_of(comm);
                            if !uses.is_empty()
                                || !expr_uses.is_empty()
                                || !self.pending_calls.is_empty()
                            {
                                self.emit(Statement {
                                    uses,
                                    expr_uses,
                                    defs: vec![],

                                    ..Default::default()
                                });
                            }
                        }
                    }
                    cases.push((child, left_targets));
                }
                "default_case" => cases.push((child, Vec::new())),
                _ => {}
            }
        }

        self.register_label_targets(join, None);
        self.break_stack.push(BreakCtx { target: join });
        for (case, left_targets) in cases {
            let cb = self.new_block();
            self.edge(head, cb);
            self.current = Some(cb);
            let mut uses = Vec::new();
            let mut expr_uses = Vec::new();
            let mut defs = Vec::new();
            for target in left_targets {
                let (u, d) = self.assign_target_parts(target, false);
                uses.extend(u);
                expr_uses.extend(self.expr_uses_of(target));
                defs.extend(d);
            }
            if !uses.is_empty()
                || !expr_uses.is_empty()
                || !defs.is_empty()
                || !self.pending_calls.is_empty()
            {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs,

                    ..Default::default()
                });
            }
            self.gen_case_body(case);
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.break_stack.pop();
        self.edge(head, join);
        self.current = Some(join);
    }

    /// Generate the `statement_list` body of a switch/select case.
    fn gen_case_body(&mut self, case: Node) {
        let mut cursor = case.walk();
        for child in case.named_children(&mut cursor) {
            if child.kind() == "statement_list" {
                self.gen_seq(child);
            }
        }
    }

    /// `L: stmt` — the label gets its own entry block so `goto L`
    /// lands exactly at the labeled statement. In dead code the label
    /// revives the path only when a `goto` targets it.
    fn gen_labeled(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let label = node
            .child_by_field_name("label")
            .map(|l| label_text(&l, self.source));
        let inner = {
            let mut cursor = node.walk();
            let found = node
                .named_children(&mut cursor)
                .find(|c| c.kind() != "label_name");
            found
        };

        let lb = match self.current {
            Some(c) => {
                let lb = self.new_block();
                self.edge(c, lb);
                lb
            }
            None => {
                if !label
                    .as_ref()
                    .is_some_and(|l| self.goto_targets.contains(l.as_str()))
                {
                    return;
                }
                self.new_block()
            }
        };
        self.current = Some(lb);
        if let Some(name) = &label {
            self.labels.insert(name.clone(), lb);
        }
        // `L:` on a breakable statement arms label targets so
        // `break L`/`continue L` inside resolve to this construct.
        if label.is_some()
            && inner.as_ref().is_some_and(|i| {
                matches!(
                    i.kind(),
                    "for_statement"
                        | "expression_switch_statement"
                        | "type_switch_statement"
                        | "select_statement"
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

    /// `goto L` — unconditional jump to the labeled statement's entry
    /// block; the fallthrough path dies. Forward references are
    /// resolved after the whole body is generated.
    fn gen_goto(&mut self, node: Node) {
        if let Some(c) = self.current {
            if let Some(name) = node
                .named_children(&mut node.walk())
                .find(|c| c.kind() == "label_name")
                .map(|l| label_text(&l, self.source))
            {
                if let Some(&t) = self.labels.get(&name) {
                    self.edge(c, t);
                } else {
                    self.pending_gotos.push((c, name));
                }
            }
        }
        self.current = None;
    }

    /// `break` / `continue`: edge to the target and the fallthrough
    /// path dies. A label resolves through [`Self::label_targets`] to
    /// the enclosing labeled breakable's exit/continue block; labels
    /// on non-breakable statements, `continue` to a labeled
    /// `switch`/`select`, and unknown labels (all invalid Go) fall
    /// back to the innermost breakable/loop binding.
    fn gen_jump(&mut self, node: Node) {
        if let Some(c) = self.current {
            let is_break = node.kind() == "break_statement";
            let label = node
                .named_children(&mut node.walk())
                .find(|c| c.kind() == "label_name")
                .map(|l| label_text(&l, self.source));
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

    /// `return [exprs]`: emits the operands' uses plus a
    /// [`ReturnValue`] marker for interprocedural summaries — a bare
    /// `return` is a unit exit, a single operand summarizes, and
    /// multiple operands stay unsummarized (a value exit). The path
    /// dies after.
    fn gen_return(&mut self, node: Node) {
        // `return` operands may sit in an `expression_list` wrapper or
        // directly under the statement, depending on grammar version.
        let mut operands = Vec::new();
        for child in node.named_children(&mut node.walk()) {
            if child.kind() == "expression_list" {
                operands.extend(child.named_children(&mut child.walk()));
            } else {
                operands.push(child);
            }
        }
        operands.retain(|c| c.kind() != "comment");
        let value = match operands.as_slice() {
            [] => None,
            [single] => Some(*single),
            _ => None,
        };
        let has_value = !operands.is_empty();
        let rv = ReturnValue {
            expr: value.and_then(|v| expr_summary(v, self.source)),
            unit: !has_value,
            pos: pos_of(&node),
        };
        let uses = self.node_uses(node);
        let expr_uses = self.expr_uses_of(node);
        self.emit(Statement {
            uses,
            expr_uses,
            returns: vec![rv],

            ..Default::default()
        });
        self.current = None;
    }

    /// `var`/`const` declarations inside a function body: bound names
    /// are definitions, initializer expressions are uses. Type
    /// expressions are not modeled.
    fn gen_var_const(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();
        self.collect_specs(node, &mut uses, &mut expr_uses, &mut defs);
        if !uses.is_empty()
            || !expr_uses.is_empty()
            || !defs.is_empty()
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

    /// Recurse through `*_spec_list` wrappers to each `var_spec` /
    /// `const_spec`.
    fn collect_specs(
        &mut self,
        node: Node,
        uses: &mut Vec<VariableUse>,
        expr_uses: &mut Vec<ExprUse>,
        defs: &mut Vec<Definition>,
    ) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "var_spec" | "const_spec" => {
                let mut cursor = node.walk();
                let names: Vec<Node> = node.children_by_field_name("name", &mut cursor).collect();
                let def_start = defs.len();
                for name in &names {
                    defs.push(self.def(node_text(name, self.source), pos_of(name)));
                }
                if let Some(value) = node.child_by_field_name("value") {
                    uses.extend(self.node_uses(value));
                    expr_uses.extend(self.expr_uses_of(value));
                    // `var x = <literal|ident>` / `const x = ...`:
                    // record the summarized RHS for constant
                    // propagation (single-name specs only).
                    if names.len() == 1 && defs.len() == def_start + 1 {
                        if let Some(expr) = single_expression(value) {
                            defs[def_start].value = rhs_value(expr, self.source);
                            defs[def_start].rhs_is_call = is_bare_call(expr);
                        }
                    }
                }
            }
            _ => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.collect_specs(child, uses, expr_uses, defs);
                }
            }
        }
    }

    /// Definitions for one `parameter_list` (receiver or parameters):
    /// every `name` field identifier is a definition; type expressions
    /// are not uses. Returns the bound names in order for
    /// [`FunctionGraph::params`]; each definition also gets an `x = x`
    /// self-summary so interprocedural summary seeds reach return
    /// expressions.
    fn param_defs(&mut self, params: Node) -> Vec<String> {
        let mut names = Vec::new();
        let mut cursor = params.walk();
        for decl in params.named_children(&mut cursor) {
            if !matches!(
                decl.kind(),
                "parameter_declaration" | "variadic_parameter_declaration"
            ) {
                continue;
            }
            let mut defs = Vec::new();
            let mut dc = decl.walk();
            for name in decl.children_by_field_name("name", &mut dc) {
                let text = node_text(&name, self.source).to_string();
                names.push(text.clone());
                let mut def = self.def(&text, pos_of(&name));
                def.value = Some(DefValue::Var(text));
                defs.push(def);
            }
            if !defs.is_empty() {
                self.emit(Statement {
                    uses: vec![],
                    defs,
                    ..Default::default()
                });
            }
        }
        names
    }

    /// Variable uses in an expression subtree. Only `identifier` nodes
    /// count: selector fields, type names, package names' field parts,
    /// labels, and `_` use distinct node kinds and are skipped;
    /// `func_literal` interiors are a separate scope. Call records are
    /// gathered alongside for [`Statement::calls`].
    fn node_uses(&mut self, node: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_uses(node, self.source, &mut out);
        collect_calls(node, self.source, &mut self.pending_calls);
        out
    }

    /// Compound expressions read inside an expression subtree — the
    /// [`ExprUse`] counterpart of [`Self::node_uses`].
    fn expr_uses_of(&self, node: Node) -> Vec<ExprUse> {
        let mut out = Vec::new();
        collect_expr_uses(node, self.source, &mut out);
        out
    }
}

/// Label text of a `label_name` node (the `:` is not part of it, but
/// trim defensively).
fn label_text(node: &Node, source: &str) -> String {
    node_text(node, source).trim_end_matches(':').to_string()
}

/// Whether a switch/select case's statement list ends in a
/// `fallthrough` statement — the final non-comment, non-empty
/// statement, per the Go spec's placement rule.
fn case_falls_through(case: Node) -> bool {
    let mut cursor = case.walk();
    for child in case.named_children(&mut cursor) {
        if child.kind() != "statement_list" {
            continue;
        }
        let mut sc = child.walk();
        let last = child
            .named_children(&mut sc)
            .filter(|c| !matches!(c.kind(), "comment" | "empty_statement"))
            .last();
        return last.is_some_and(|c| c.kind() == "fallthrough_statement");
    }
    false
}

/// Collect every `goto` target label in a function body so dead-code
/// labels know whether they revive the path. `func_literal` bodies
/// are separate scopes and are skipped.
fn collect_goto_targets(node: Node, source: &str, out: &mut HashSet<String>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "goto_statement" => {
            if let Some(l) = node
                .named_children(&mut node.walk())
                .find(|c| c.kind() == "label_name")
            {
                out.insert(label_text(&l, source));
            }
            return;
        }
        "func_literal" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_goto_targets(child, source, out);
    }
}

/// Collect variable-use positions from an expression subtree.
fn collect_uses(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" => {
            out.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        "func_literal" => {
            out.extend(func_literal_capture_uses(node, source));
            return;
        }
        "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_uses(child, source, out);
    }
}

/// Variables a `func_literal` body reads from the enclosing scope:
/// uses in the literal's own graph with no reaching definition
/// inside it (parameters are local to the literal). Mirrors the Rust
/// closure-capture rule in `rust::cfg`.
fn func_literal_capture_uses(lit: Node, source: &str) -> Vec<VariableUse> {
    let graph = build_function(source, lit);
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

/// Collect compound-expression uses from an expression subtree.
/// Every `binary_expression`/`unary_expression` node that
/// [`rhs_value`] summarizes to a [`DefValue::Expr`] tree is recorded
/// at its own position; children are still visited so nested
/// subexpressions each get their own use. Traversal scope rules
/// mirror [`collect_uses`]: `func_literal` interiors are a separate
/// scope.
fn collect_expr_uses(node: Node, source: &str, out: &mut Vec<ExprUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "binary_expression" | "unary_expression" => {
            if let Some(DefValue::Expr(e @ (Expr::Unary { .. } | Expr::Binary { .. }))) =
                rhs_value(node, source)
            {
                out.push(ExprUse {
                    expr: e,
                    pos: pos_of(&node),
                });
            }
        }
        "func_literal" | "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_expr_uses(child, source, out);
    }
}

/// Whether an assignment left side is exactly one identifier target
/// (`expression_list` wrapper or a bare identifier).
fn single_identifier(node: Node) -> bool {
    if node.kind() == "identifier" {
        return true;
    }
    let kids: Vec<Node> = node.named_children(&mut node.walk()).collect();
    kids.len() == 1 && kids[0].kind() == "identifier"
}

/// The single expression inside an `expression_list` (or the node
/// itself when it is not a list), for RHS summarization.
fn single_expression(node: Node) -> Option<Node> {
    if node.kind() != "expression_list" {
        return Some(node);
    }
    let kids: Vec<Node> = node.named_children(&mut node.walk()).collect();
    (kids.len() == 1).then_some(kids[0])
}

/// Unwrap `expression_list` and `parenthesized_expression` wrappers
/// around a single expression — condition operands and `for`
/// conditions arrive in these shapes.
fn unwrap_expr(mut node: Node) -> Node {
    loop {
        let inner = match node.kind() {
            "expression_list" | "parenthesized_expression" => {
                let kids: Vec<Node> = node.named_children(&mut node.walk()).collect();
                (kids.len() == 1).then_some(kids[0])
            }
            _ => None,
        };
        match inner {
            Some(k) => node = k,
            None => return node,
        }
    }
}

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

/// `true` when `expr` mentions `var` — used by the while-induction
/// recognizer to reject updates followed by in-block uses.
fn expr_has_var(expr: &Expr, var: &str) -> bool {
    match expr {
        Expr::Var(v) => v == var,
        Expr::Unary { expr, .. } => expr_has_var(expr, var),
        Expr::Binary { lhs, rhs, .. } => expr_has_var(lhs, var) || expr_has_var(rhs, var),
        _ => false,
    }
}

/// The identifier an assignment left side binds: a bare `identifier`
/// or an `expression_list` wrapping exactly one.
fn bound_ident(node: Node, source: &str) -> Option<String> {
    let inner = if node.kind() == "expression_list" {
        let kids: Vec<Node> = node.named_children(&mut node.walk()).collect();
        (kids.len() == 1).then_some(kids[0])?
    } else {
        node
    };
    (inner.kind() == "identifier").then(|| node_text(&inner, source).to_string())
}

/// `true` when `node` summarizes to a positive integer literal — the
/// only step size the induction model can prove ascending.
fn positive_int_literal(node: Node, source: &str) -> bool {
    matches!(
        rhs_value(node, source),
        Some(DefValue::Const(ConstValue::Int(v))) if v > 0
    )
}

/// `true` when `update` is a constant step on `var` directed toward
/// the loop bound: `i++`, `i += <pos int>`, or `i = i + <pos int>` /
/// `i = <pos int> + i` ascending; `i--`, `i -= <pos int>`, or
/// `i = i - <pos int>` descending (`i = <pos int> - i` is not
/// monotone). Non-constant or non-positive steps do not fit the
/// [`LoopInduction`] range shape.
fn update_steps_var(update: Node, var: &str, source: &str, descending: bool) -> bool {
    match update.kind() {
        "inc_statement" | "dec_statement" => {
            if (update.kind() == "dec_statement") != descending {
                return false;
            }
            let kids: Vec<Node> = update.named_children(&mut update.walk()).collect();
            kids.len() == 1 && kids[0].kind() == "identifier" && node_text(&kids[0], source) == var
        }
        "assignment_statement" => {
            let Some(op) = update.child_by_field_name("operator") else {
                return false;
            };
            let (Some(l), Some(r)) = (
                update.child_by_field_name("left"),
                update.child_by_field_name("right"),
            ) else {
                return false;
            };
            if bound_ident(l, source).as_deref() != Some(var) {
                return false;
            }
            // Operands arrive wrapped in `expression_list`; unwrap
            // single-element lists before inspecting them.
            let Some(r) = single_expression(r) else {
                return false;
            };
            let compound = if descending { "-=" } else { "+=" };
            let bin_op = if descending { "-" } else { "+" };
            match node_text(&op, source) {
                op_text if op_text == compound => positive_int_literal(r, source),
                "=" => {
                    if r.kind() != "binary_expression" {
                        return false;
                    }
                    let Some((bop, rl, rr)) = binary_parts(r, source) else {
                        return false;
                    };
                    if bop != bin_op {
                        return false;
                    }
                    let rl_var = rl.kind() == "identifier" && node_text(&rl, source) == var;
                    let rr_var = rr.kind() == "identifier" && node_text(&rr, source) == var;
                    let pos_lit = |n: Node| {
                        single_expression(n).is_some_and(|e| positive_int_literal(e, source))
                    };
                    if descending {
                        // `i = i - k` only — `i = k - i` is not a
                        // monotone step.
                        rl_var && pos_lit(rr)
                    } else {
                        (rl_var && pos_lit(rr)) || (rr_var && pos_lit(rl))
                    }
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Recognize `for i := start; i <cmp> end; <constant step>` — the Go
/// clause induction shape (X10), ascending (`i < n; i++`) or
/// descending (`i > 0; i--`). Returns the variable, start/end
/// expression summaries, the inclusive flag, the direction, and the
/// loop position. Only `<`/`<=`/`>`/`>=` conditions with the
/// variable on either side qualify; anything else stays unmodeled.
fn for_clause_induction(
    init: Option<Node>,
    cond: Option<Node>,
    update: Option<Node>,
    source: &str,
) -> Option<LoopInduction> {
    let init = init?;
    let cond = cond?;
    let update = update?;
    if !matches!(
        init.kind(),
        "short_var_declaration" | "assignment_statement"
    ) {
        return None;
    }
    // The initializer must *bind* the variable (`:=`/`=`), not
    // op-assign it — `for i += 1; ...` does not reset `i`.
    if init
        .child_by_field_name("operator")
        .is_some_and(|op| !matches!(node_text(&op, source), ":=" | "="))
    {
        return None;
    }
    let var = bound_ident(init.child_by_field_name("left")?, source)?;
    let start = init
        .child_by_field_name("right")
        .and_then(single_expression)
        .and_then(|e| expr_summary(e, source));

    if cond.kind() != "binary_expression" {
        return None;
    }
    let (op, l, r) = binary_parts(cond, source)?;
    let l = unwrap_expr(l);
    let r = unwrap_expr(r);
    // `var <cmp> end` with the variable on either side — `end >
    // var` flips the comparison. `var` is fixed by the initializer,
    // so try the left operand first, then the right.
    let pos = pos_of(&init);
    for (var_side, end_side, op) in [(l, r, op), (r, l, flip_cmp_text(op))] {
        if var_side.kind() != "identifier" || node_text(&var_side, source) != var {
            continue;
        }
        let (inclusive, descending) = match op {
            "<" => (false, false),
            "<=" => (true, false),
            ">" => (false, true),
            ">=" => (true, true),
            _ => continue,
        };
        if !update_steps_var(update, var.as_str(), source, descending) {
            continue;
        }
        return Some(LoopInduction {
            var: var.clone(),
            start: start.clone(),
            end: expr_summary(end_side, source),
            inclusive,
            descending,
            step: None,
            pos,
            region: None,
        });
    }
    None
}

/// Summarize an expression for call arguments, receivers, and return
/// operands: the [`rhs_value`] leaf summary converted to an [`Expr`]
/// tree; `None` for unsummarizable expressions.
fn expr_summary(node: Node, source: &str) -> Option<Expr> {
    rhs_value(node, source).map(def_to_expr)
}

/// Build a [`CallRecord`] for a `call_expression` node. A
/// `selector_expression` callee (`x.M(...)`, `pkg.F(...)`) is recorded
/// as a method call whose receiver is summarized separately — Go
/// method calls and package-qualified calls are syntactically
/// identical, so resolution decides; every other callee form is a
/// path call. Arguments keep positional alignment: unsummarizable
/// arguments record `None`.
fn call_record(node: Node, source: &str) -> Option<CallRecord> {
    let func = node.child_by_field_name("function")?;
    let method = func.kind() == "selector_expression";
    let receiver = if method {
        func.child_by_field_name("operand")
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

/// Collect [`CallRecord`]s from an expression subtree: every
/// `call_expression` node contributes one record, and the walk
/// descends into it so nested calls (arguments, receivers) are
/// recorded separately. `func_literal` interiors are skipped — their
/// calls belong to their own graphs.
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
        "func_literal" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_calls(child, source, out);
    }
}

/// `true` when `node` is exactly one call expression — the `x = f()`
/// shape. Parentheses unwrap; conversions share `call_expression`
/// but resolve to no summary, and `go`/`defer`/`<-ch`/index
/// expressions stay `false`. Feeds [`Definition::rhs_is_call`] for
/// the interprocedural constant-propagation consumer (AUDIT-DF-006).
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
        "call_expression" => true,
        _ => false,
    }
}

/// Summarize an assignment/spec right-hand side for constant
/// propagation: literals become [`DefValue::Const`], bare identifiers
/// become [`DefValue::Var`] copies, parenthesized expressions unwrap,
/// unary `-`/`+` on integer literals negates; everything else (calls,
/// floats, imaginary/complex literals, `iota`) is `None`.
fn rhs_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match node.kind() {
        "parenthesized_expression" => node
            .named_children(&mut node.walk())
            .next()
            .and_then(|inner| rhs_value(inner, source)),
        "int_literal" => {
            go_int(node_text(&node, source)).map(|i| DefValue::Const(ConstValue::Int(i)))
        }
        "rune_literal" => {
            let text = node_text(&node, source);
            let inner = text
                .strip_prefix('\'')
                .and_then(|t| t.strip_suffix('\''))
                .unwrap_or(text);
            Some(DefValue::Const(ConstValue::Str(inner.to_string())))
        }
        "interpreted_string_literal" | "raw_string_literal" => {
            let text = node_text(&node, source);
            let quote = text.chars().next()?;
            if quote != '"' && quote != '`' {
                return None;
            }
            let close = if quote == '`' { '`' } else { '"' };
            let inner = text
                .strip_prefix(quote)
                .and_then(|t| t.strip_suffix(close))
                .unwrap_or(text);
            Some(DefValue::Const(ConstValue::Str(inner.to_string())))
        }
        "true" => Some(DefValue::Const(ConstValue::Bool(true))),
        "false" => Some(DefValue::Const(ConstValue::Bool(false))),
        "nil" => Some(DefValue::Const(ConstValue::Null)),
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

/// Map a Go compound-assignment operator (`+=`, `-=`, ...) to the
/// [`BinOp`] of the spelled-out `x <op> e` update shape. Bitwise and
/// shift assignments have no [`BinOp`] counterpart and return `None`.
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

/// Convert a [`DefValue`] leaf summary into an [`Expr`] operand.
fn def_to_expr(d: DefValue) -> Expr {
    match d {
        DefValue::Const(c) => Expr::Const(c),
        DefValue::Var(v) => Expr::Var(v),
        DefValue::Variant(v) => Expr::Variant(v),
        DefValue::Expr(e) => e,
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
    let op = node.child_by_field_name("operator")?;
    let arg = node.child_by_field_name("operand")?;
    let op_text = node_text(&op, source);
    let mut inner = arg;
    while inner.kind() == "parenthesized_expression" {
        inner = inner.named_children(&mut inner.walk()).next()?;
    }
    if inner.kind() == "int_literal" && matches!(op_text, "-" | "+") {
        let sign: i64 = if op_text == "-" { -1 } else { 1 };
        return go_int(node_text(&inner, source))
            .map(|i| DefValue::Const(ConstValue::Int(sign * i)));
    }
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

/// Parse a Go `int_literal` as `i64`: decimal/`0x`/`0o`/`0b` radixes,
/// `_` separators, and an optional `i` suffix on the radix prefix
/// (`0x1i` is invalid; suffix handling is not needed — Go int literals
/// carry no type suffix).
fn go_int(text: &str) -> Option<i64> {
    let t = text.replace('_', "");
    let (radix, digits) = if let Some(h) = t.strip_prefix("0x") {
        (16, h)
    } else if let Some(b) = t.strip_prefix("0b") {
        (2, b)
    } else if let Some(o) = t.strip_prefix("0o") {
        (8, o)
    } else {
        (10, t.as_str())
    };
    if digits.is_empty() || digits.contains(['.', 'e', 'E']) {
        return None;
    }
    i64::from_str_radix(digits, radix).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::dataflow::{dead_stores, reaching_definitions, unreachable_blocks};

    fn fixture(rel: &str) -> PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/go-sample")
            .join(rel)
    }

    fn parse_str(src: &str) -> GoFile {
        GoFile::parse_str(PathBuf::from("t.go"), src.to_string())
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
    fn extracts_graphs_for_fixture_functions() {
        let f = GoFile::parse(&fixture("main.go")).unwrap();
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        for b in &graphs[0].blocks {
            for &s in &b.successors {
                assert!(s < graphs[0].blocks.len());
            }
        }
    }

    #[test]
    fn params_and_receiver_become_entry_defs() {
        let src = "package p\n\ntype T struct{}\n\nfunc (t T) M(a int, b string) int {\n\treturn a\n}\n\nfunc free(x int) {\n\t_ = x\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let m = graph_for(&graphs, "M");
        let defs = all_defs(m);
        assert!(defs.contains(&"t"));
        assert!(defs.contains(&"a"));
        assert!(defs.contains(&"b"));
        let free = graph_for(&graphs, "free");
        assert!(all_defs(free).contains(&"x"));
    }

    #[test]
    fn short_var_and_assign_defs_and_uses() {
        let src = "package p\n\nfunc f() {\n\tx := 1\n\ty := x + 2\n\tx += y\n\tvar z = y\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["x", "y", "z"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
        let uses = all_uses(g);
        assert!(uses.contains(&"x")); // RHS of y := x + 2 and x += y
        assert!(uses.contains(&"y")); // var z = y and x += y
    }

    #[test]
    fn selector_and_type_names_are_not_uses() {
        let src = "package p\n\nimport \"fmt\"\n\ntype T struct{ F int }\n\nfunc f(t T) {\n\tfmt.Println(t.F)\n\tu := T{1}\n\t_ = u\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        // `t` (operand) and `u` are uses; `fmt`'s field `Println`, the
        // selector field `F`, and type names `T`/`fmt`-qualified parts
        // must not appear as separate field uses. `fmt` itself is an
        // identifier operand and does count (package qualifier is a
        // name-only approximation, same as other frontends).
        assert!(uses.contains(&"t"));
        assert!(uses.contains(&"u"));
        assert!(!uses.contains(&"Println"));
        assert!(!uses.contains(&"F"));
    }

    #[test]
    fn if_else_produces_join_block() {
        let src = "package p\n\nfunc f(x int) int {\n\tif x > 0 {\n\t\treturn 1\n\t} else if x < 0 {\n\t\treturn -1\n\t}\n\treturn 0\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // All paths through if/else-if converge before `return 0`.
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
        // Entry block branches: find the block containing `x > 0` use.
        let cond_uses: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter())
            .filter(|u| u.variable == "x")
            .collect();
        assert!(cond_uses.len() >= 2); // x > 0 and x < 0
    }

    #[test]
    fn for_loop_has_back_edge_and_range_defs() {
        let src = "package p\n\nfunc f(xs []int) int {\n\tsum := 0\n\tfor i, v := range xs {\n\t\tsum += v\n\t\t_ = i\n\t}\n\tfor j := 0; j < 3; j++ {\n\t\tsum += j\n\t}\n\treturn sum\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["sum", "i", "v", "j"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
        // Back edges exist: some block's successor has a smaller id.
        assert!(g
            .blocks
            .iter()
            .any(|b| { b.successors.iter().any(|&s| s <= b.id) }));
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
    }

    /// `for j := 0; j < 10; j++` records a [`LoopInduction`]
    /// (X10 while-style slice) and `induction_bounds` refines uses
    /// inside the body and update — but not the condition-block use,
    /// where `j` may already exceed the bound.
    #[test]
    fn for_clause_records_induction_bounds() {
        use strata_core::dataflow::induction_bounds;
        let src = "package p\n\nfunc f() int {\n\tsum := 0\n\tfor j := 0; j < 10; j++ {\n\t\tsum += j\n\t}\n\treturn sum\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert_eq!(ind.var, "j");
        assert!(!ind.inclusive);
        assert!(ind.region.is_some());
        let facts = induction_bounds(g);
        // Body use (`sum += j`, row 5) and update use (`j++`, row 4)
        // refine to [0, 9]; the condition use on row 4 stays
        // unrefined because the header block is excluded.
        assert_eq!(facts.len(), 2, "facts: {facts:?}");
        assert!(facts.iter().all(|f| f.variable == "j"));
        assert!(facts.iter().all(|f| f.lo == Some(0) && f.hi == Some(9)));
        assert!(facts.iter().any(|f| f.use_pos.row == 5));
    }

    /// `for i < n { ... i++ }` — the Go while-style loop — records a
    /// [`LoopInduction`] (X10): the step lives in the body and the
    /// condition block doubles as header and latch. `i--` under `i >
    /// 0` records descending; `++`, `+= k`, `= i + k`, `--`, `-= k`,
    /// `= i - k` steps all record.
    #[test]
    fn while_induction_records_bounds() {
        use strata_core::dataflow::induction_bounds;
        for (src, descending, inclusive) in [
            (
                "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i < n {\n\t\tg(i)\n\t\ti++\n\t}\n}\n",
                false,
                false,
            ),
            (
                "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i <= n {\n\t\tg(i)\n\t\ti += 2\n\t}\n}\n",
                false,
                true,
            ),
            (
                "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i < n {\n\t\tg(i)\n\t\ti = i + 3\n\t}\n}\n",
                false,
                false,
            ),
            (
                "package p\n\nfunc f(n int) {\n\ti := n\n\tfor i > 0 {\n\t\tg(i)\n\t\ti--\n\t}\n}\n",
                true,
                false,
            ),
            (
                "package p\n\nfunc f(n int) {\n\ti := n\n\tfor i >= 0 {\n\t\tg(i)\n\t\ti -= 2\n\t}\n}\n",
                true,
                true,
            ),
            (
                "package p\n\nfunc f(n int) {\n\ti := n\n\tfor i > 0 {\n\t\tg(i)\n\t\ti = i - 1\n\t}\n}\n",
                true,
                false,
            ),
            // Flipped: `n > i` ≡ `i < n` (ascending).
            (
                "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor n > i {\n\t\tg(i)\n\t\ti++\n\t}\n}\n",
                false,
                false,
            ),
            // Flipped: `0 < i` ≡ `i > 0` (descending).
            (
                "package p\n\nfunc f(n int) {\n\ti := n\n\tfor 0 < i {\n\t\tg(i)\n\t\ti--\n\t}\n}\n",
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

        // End-to-end: constant bounds refine uses inside the body.
        let f = parse_str(
            "package p\n\nfunc f() {\n\ti := 10\n\tfor i > 0 {\n\t\tg(i)\n\t\ti--\n\t}\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let facts = induction_bounds(g);
        assert!(!facts.is_empty(), "expected induction-bound facts");
        assert!(
            facts
                .iter()
                .all(|f| f.variable == "i" && f.lo == Some(1) && f.hi == Some(10)),
            "facts: {facts:?}"
        );
    }

    /// While-style `for` loops reject unmodeled shapes (X10):
    /// non-constant or nonlinear steps, mismatched direction,
    /// post-update uses, multiple updates, and `!=` conditions.
    #[test]
    fn while_induction_rejects_unmodeled_shapes() {
        for src in [
            // Non-constant step.
            "package p\n\nfunc f(n, k int) {\n\ti := 0\n\tfor i < n {\n\t\tg(i)\n\t\ti += k\n\t}\n}\n",
            // Nonlinear step.
            "package p\n\nfunc f(n int) {\n\ti := 1\n\tfor i < n {\n\t\tg(i)\n\t\ti *= 2\n\t}\n}\n",
            // Descending condition with an ascending step.
            "package p\n\nfunc f(n int) {\n\ti := n\n\tfor i > 0 {\n\t\tg(i)\n\t\ti++\n\t}\n}\n",
            // `i = k - i` is not a monotone step.
            "package p\n\nfunc f(n int) {\n\ti := n\n\tfor i > 0 {\n\t\tg(i)\n\t\ti = 10 - i\n\t}\n}\n",
            // A use after the update could observe the post-step
            // value.
            "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i < n {\n\t\ti++\n\t\tg(i)\n\t}\n}\n",
            // Two updates in the region are not a single step.
            "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i < n {\n\t\tg(i)\n\t\ti++\n\t\ti++\n\t}\n}\n",
            // `!=` is not a range bound.
            "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i != n {\n\t\tg(i)\n\t\ti++\n\t}\n}\n",
            // No update at all.
            "package p\n\nfunc f(n int) {\n\ti := 0\n\tfor i < n {\n\t\tg(i)\n\t}\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }

    /// `for j := n; j > 0; j--` records a descending [`LoopInduction`]
    /// (X10): `>`/`>=` conditions pair with `j--`/`j -= k`/`j = j - k`
    /// steps only.
    #[test]
    fn for_clause_descending_records_induction() {
        for (src, inclusive) in [
            (
                "package p\n\nfunc f(n int) {\n\tfor j := n; j > 0; j-- {\n\t\tg(j)\n\t}\n}\n",
                false,
            ),
            (
                "package p\n\nfunc f(n int) {\n\tfor j := n; j >= 0; j -= 2 {\n\t\tg(j)\n\t}\n}\n",
                true,
            ),
            (
                "package p\n\nfunc f(n int) {\n\tfor j := n; j > 0; j = j - 1 {\n\t\tg(j)\n\t}\n}\n",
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

    /// Flipped comparisons (`n > j`, `0 <= j`) normalize to the
    /// variable-on-left form before direction checks (X10).
    #[test]
    fn for_clause_flipped_comparison_records_induction() {
        for (src, descending, inclusive) in [
            (
                "package p\n\nfunc f(n int) {\n\tfor j := 0; n > j; j++ {\n\t\tg(j)\n\t}\n}\n",
                false,
                false,
            ),
            (
                "package p\n\nfunc f(n int) {\n\tfor j := n; 0 <= j; j-- {\n\t\tg(j)\n\t}\n}\n",
                true,
                true,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert_eq!(ind.var, "j", "src: {src}");
            assert_eq!(ind.descending, descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
        }
    }

    /// Non-ascending or unrecognised clause shapes record nothing.
    #[test]
    fn for_clause_induction_rejects_unsupported_shapes() {
        for src in [
            // A descending condition with an ascending step is not
            // a coherent induction.
            "package p\n\nfunc f(n int) {\n\tfor j := n; j > 0; j++ {\n\t}\n}\n",
            // `j = k - j` is not a monotone step.
            "package p\n\nfunc f(n int) {\n\tfor j := n; j > 0; j = 10 - j {\n\t}\n}\n",
            // `>` condition with ascending step — wrong direction.
            "package p\n\nfunc f() {\n\tfor j := 0; j > 10; j++ {\n\t}\n}\n",
            // Op-assign initializer does not rebind.
            "package p\n\nfunc f() {\n\tj := 0\n\tfor j += 1; j < 10; j++ {\n\t}\n}\n",
            // Multi-variable initializer.
            "package p\n\nfunc f() {\n\tfor j, k := 0, 1; j < 10; j++ {\n\t\t_ = k\n\t}\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }

    #[test]
    fn break_and_continue_target_loops() {
        let src = "package p\n\nfunc f() {\n\tfor {\n\t\tif done() {\n\t\t\tbreak\n\t\t}\n\t\tcontinue\n\t}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `break` must reach the loop-exit block: some edge goes to a
        // block with no successors that is not the entry.
        let sinks: Vec<_> = g
            .blocks
            .iter()
            .filter(|b| b.successors.is_empty())
            .collect();
        assert!(!sinks.is_empty());
        // continue inside the loop creates a back edge to the loop head.
        assert!(g
            .blocks
            .iter()
            .any(|b| { b.successors.iter().any(|&s| s < b.id) }));
    }

    /// Reaching definitions at the use of `var` on `use_row`: the rows
    /// of the definitions that may reach it.
    fn reaching_rows(g: &FunctionGraph, var: &str, use_row: usize) -> Vec<usize> {
        reaching_definitions(g)
            .into_iter()
            .find(|r| r.variable == var && r.use_pos.row == use_row)
            .unwrap_or_else(|| panic!("no reaching-definitions result for {var} at row {use_row}"))
            .reaching
            .iter()
            .map(|d| d.pos.row)
            .collect()
    }

    #[test]
    fn labeled_break_exits_enclosing_loop() {
        let src = "package p\n\nfunc f() {\n\tx := 0\nOuter:\n\tfor {\n\t\tfor {\n\t\t\tx = 1\n\t\t\tbreak Outer\n\t\t}\n\t\tx = 2\n\t}\n\ty := x\n\t_ = y\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `break Outer` exits both loops, so only the `x = 1` def (row 7)
        // reaches `y := x` (row 12); `x = 2` (row 10) is unreachable and
        // `x := 0` (row 3) is killed. With unlabeled-break semantics the
        // outer loop never exits and the use has no result at all.
        assert_eq!(reaching_rows(g, "x", 12), vec![7]);
    }

    #[test]
    fn labeled_break_exits_past_inner_switch() {
        let src = "package p\n\nfunc f() {\n\tx := 0\nOuter:\n\tfor {\n\t\tswitch {\n\t\tdefault:\n\t\t\tx = 1\n\t\t\tbreak Outer\n\t\t}\n\t\tx = 2\n\t}\n\ty := x\n\t_ = y\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // Every path to the loop exit passes through `x = 1` (row 8)
        // before `break Outer`; `x = 2` (row 11) is redefined before
        // the break on every path.
        assert_eq!(reaching_rows(g, "x", 13), vec![8]);
    }

    #[test]
    fn labeled_continue_targets_labeled_loop() {
        let src = "package p\n\nfunc f() {\n\ti := 0\nL:\n\tfor i < 3 {\n\t\ti++\n\t\tfor {\n\t\t\tcontinue L\n\t\t}\n\t\ti = 99\n\t}\n\t_ = i\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // The outer condition `i < 3` use is at row 5; its block is the
        // labeled loop's continue target.
        let cond_block = g
            .blocks
            .iter()
            .position(|b| {
                b.statements
                    .iter()
                    .flat_map(|s| s.uses.iter())
                    .any(|u| u.variable == "i" && u.pos.row == 5)
            })
            .expect("no block evaluates `i < 3`");
        // `continue L` jumps to the outer condition: a reachable,
        // statement-free block (the inner loop body) edges to it. The
        // unreachable inner-loop exit also edges there but has no
        // predecessors, so require one.
        assert!(g.blocks.iter().any(|b| {
            b.statements.is_empty()
                && b.successors.contains(&cond_block)
                && g.blocks.iter().any(|p| p.successors.contains(&b.id))
        }));
        assert!(!reaching_definitions(g).is_empty());
    }

    #[test]
    fn switch_and_select_generate_cases() {
        let src = "package p\n\nfunc f(x int, ch chan int) {\n\tswitch x {\n\tcase 1:\n\t\ta()\n\tcase 2, 3:\n\t\tb()\n\tdefault:\n\t\tc()\n\t}\n\tselect {\n\tcase v := <-ch:\n\t\t_ = v\n\tdefault:\n\t\td()\n\t}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"v")); // select case binding
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
    }

    #[test]
    fn expression_switch_fallthrough_edges_to_next_case() {
        let src = "package p\n\nfunc f(x int) {\n\tswitch x {\n\tcase 1:\n\t\ta := 1\n\t\t_ = a\n\t\tfallthrough\n\tcase 2:\n\t\tb := a\n\t\t_ = b\n\t}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `a := 1` (row 5) reaches the `a` use in `b := a` (row 9)
        // only via the fallthrough edge into case 2.
        let results = reaching_definitions(g);
        let reach = results
            .iter()
            .find(|r| r.variable == "a" && r.use_pos.row == 9)
            .expect("use of a in `b := a`");
        assert!(
            reach.reaching.iter().any(|d| d.pos.row == 5),
            "fallthrough should carry a's def into case 2: {reach:?}"
        );
    }

    #[test]
    fn func_literal_captures_are_uses_of_enclosing_function() {
        let src = "package p\n\nfunc f() {\n\tg := func() {\n\t\th()\n\t}\n\tg()\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        // `f` plus one graph for the literal.
        assert_eq!(graphs.len(), 2);
        let f_graph = graph_for(&graphs, "f");
        let uses = all_uses(f_graph);
        // `h` is free inside the literal: a capture use of `f` too.
        assert!(uses.contains(&"g"));
        assert!(uses.contains(&"h"));
    }

    #[test]
    fn func_literal_gets_own_graph() {
        let src = "package p\n\nfunc f() {\n\tg := func(x int) int {\n\t\ty := x + 1\n\t\treturn y\n\t}\n\t_ = g\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<func_literal@"))
            .expect("literal graph");
        // Parameter `x` is an entry def; `y` is defined and used.
        let defs = all_defs(lit);
        assert!(defs.contains(&"x"), "missing param def x: {defs:?}");
        assert!(defs.contains(&"y"), "missing def y: {defs:?}");
        let uses = all_uses(lit);
        assert!(uses.contains(&"x"), "missing use x: {uses:?}");
        assert!(uses.contains(&"y"), "missing use y: {uses:?}");
        // No defs/uses leak between the two graphs.
        let fdefs = all_defs(graph_for(&graphs, "f"));
        assert!(!fdefs.contains(&"y"));
    }

    #[test]
    fn nested_func_literals_get_separate_graphs() {
        let src = "package p\n\nvar f = func() func() {\n\treturn func() {\n\t\tg()\n\t}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        // Two literals, no named declarations.
        assert_eq!(graphs.len(), 2);
        assert!(graphs.iter().all(|g| g.name.starts_with("<func_literal@")));
        let names: std::collections::HashSet<_> = graphs.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names.len(), 2, "literal names must be unique");
        // `g` is used by the inner literal; being free there, it
        // propagates to the outer literal's captures as well.
        let with_g: Vec<_> = graphs
            .iter()
            .filter(|g| all_uses(g).contains(&"g"))
            .collect();
        assert_eq!(with_g.len(), 2, "both literals should use g");
        assert!(with_g.iter().all(|g| g.name.starts_with("<func_literal@")));
    }

    #[test]
    fn var_and_const_specs_bind_names() {
        let src = "package p\n\nfunc f() {\n\tvar a, b = 1, 2\n\tconst c = a + b\n\tvar (\n\t\td = c\n\t\te int\n\t)\n\t_, _, _, _ = a, b, c, d\n\t_ = e\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "b", "c", "d", "e"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
    }

    #[test]
    fn op_assign_reads_target() {
        let src = "package p\n\nfunc f() {\n\tx := 1\n\tx += 2\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let results = reaching_definitions(g);
        // The `x += 2` use of x should be reached by the `x := 1` def.
        let x_uses: Vec<_> = results.iter().filter(|r| r.variable == "x").collect();
        assert!(x_uses.iter().any(|r| !r.reaching.is_empty()));
    }

    #[test]
    fn dead_stores_on_go_cfg() {
        let src = "package p\n\nfunc f() int {\n\tx := 1\n\ty := 2\n\treturn y\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let stores = dead_stores(g);
        assert_eq!(stores.len(), 1);
        assert_eq!(stores[0].variable, "x");
    }

    #[test]
    fn graphs_carry_file_build_variant() {
        let f = parse_str(
            "//go:build linux && amd64\n\npackage p\n\nfunc f() {\n\tx := 1\n\t_ = x\n}\n",
        );
        let graphs = function_graphs_with_variants(&f);
        assert_eq!(graphs.len(), 1);
        assert_eq!(graphs[0].1.platform.as_deref(), Some("linux"));
        assert!(graphs[0].1.features.contains("amd64"));

        // Unconstrained files stay agnostic.
        let f = parse_str("package p\n\nfunc f() {}\n");
        let graphs = function_graphs_with_variants(&f);
        assert!(graphs[0].1.is_agnostic());
    }

    #[test]
    fn fixture_transform_record_graph() {
        let f = GoFile::parse(&fixture("internal/transform/transform.go")).unwrap();
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "TransformRecord");
        // `s` parameter reaches the strings.TrimSpace call site use.
        let results = reaching_definitions(g);
        assert!(results
            .iter()
            .any(|r| r.variable == "s" && !r.reaching.is_empty()));
        // Method Format also gets a graph.
        assert!(graphs.iter().any(|g| g.name == "Format"));
    }

    #[test]
    fn goto_and_labels_create_jump_edges() {
        let src = "package p\n\nfunc f() {\n\tx := 1\n\tif x > 0 {\n\t\tgoto Done\n\t}\n\tx = 2\nDone:\n\ty := x\n\t_ = y\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `y := x` (row 9) is reached by both `x := 1` (row 3, via the
        // goto edge) and `x = 2` (row 7, via fallthrough).
        let results = reaching_definitions(g);
        let reach = results
            .iter()
            .find(|r| r.variable == "x" && r.use_pos.row == 9)
            .expect("use of x in `y := x`");
        let rows: Vec<usize> = reach.reaching.iter().map(|d| d.pos.row).collect();
        assert!(rows.contains(&3), "goto path should reach x:=1: {rows:?}");
        assert!(rows.contains(&7), "fallthrough should reach x=2: {rows:?}");
    }

    #[test]
    fn goto_kills_fallthrough_until_next_targeted_label() {
        let src = "package p\n\nfunc f() {\n\tx := 1\n\tgoto End\n\ty := compute()\n\tz := 3\nEnd:\n\t_ = x\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `y := compute()` and `z := 3` are unreachable: no label
        // targets them, so they lower into orphan blocks reported by
        // `unreachable-blocks` rather than the live path.
        let unreachable = unreachable_blocks(g);
        assert!(
            unreachable
                .iter()
                .any(|u| u.variables.iter().any(|v| v == "y")
                    && u.variables.iter().any(|v| v == "z")),
            "dead code should surface `y`/`z`: {unreachable:?}"
        );
    }

    #[test]
    fn backward_goto_loops_to_earlier_label() {
        let src = "package p\n\nfunc f() {\n\tn := 0\nLoop:\n\tn++\n\tif n < 10 {\n\t\tgoto Loop\n\t}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // The goto edge targets the label's entry block, which has a
        // smaller id than the goto's block (a backward edge).
        assert!(g
            .blocks
            .iter()
            .any(|b| b.successors.iter().any(|&s| s < b.id)));
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
    }

    #[test]
    fn constant_values_recorded_and_propagated() {
        use strata_core::dataflow::constant_propagation;
        let f = parse_str(
            "package p\n\nfunc f() int {\n\
            \tx := 5\n\
            \ty := x\n\
            \tz := x + 1\n\
            \tn := -3\n\
            \tvar c = 0x10\n\
            \treturn x + y + z + n + c\n\
            }\n",
        );
        let g = function_graphs(&f).remove(0);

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
        assert_eq!(def_value("c"), Some(DefValue::Const(ConstValue::Int(16))));

        let facts = constant_propagation(&g);
        let by_var: std::collections::HashMap<&str, &ConstValue> = facts
            .iter()
            .map(|f| (f.variable.as_str(), &f.value))
            .collect();
        assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("n"), Some(&&ConstValue::Int(-3)));
        assert_eq!(by_var.get("c"), Some(&&ConstValue::Int(16)));
        assert_eq!(by_var.get("z"), Some(&&ConstValue::Int(6)));
    }

    /// `nil` lowers to `ConstValue::Null` so `null-analysis` can prove
    /// definitely-null uses (roadmap 2D/D6 item 4).
    #[test]
    fn nil_literal_records_null_value() {
        let f = parse_str(
            "package p\n\nfunc f() {\n\
            \tvar x = nil\n\
            \t_ = x\n\
            }\n",
        );
        let g = function_graphs(&f).remove(0);
        let def_value = |var: &str| {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == var)
                .and_then(|d| d.value.clone())
        };
        assert_eq!(def_value("x"), Some(DefValue::Const(ConstValue::Null)));
    }

    /// Compound expressions in read positions (assignment RHS,
    /// conditions, call arguments, return values) are recorded as
    /// `ExprUse`s, and `available_expressions` reports per-site
    /// availability.
    #[test]
    fn records_compound_expression_uses() {
        use strata_core::dataflow::available_expressions;

        let f = parse_str(
            "package p\n\
            func f(a, b int) int {\n\
            \ts := a + b\n\
            \tif a+b > 0 {\n\
            \t\tg(a + b)\n\
            \t}\n\
            \treturn a * b\n\
            }\n",
        );
        let g = function_graphs(&f).remove(0);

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

        let recorded: Vec<&Expr> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.expr_uses.iter().map(|u| &u.expr))
            .collect();
        assert_eq!(recorded.iter().filter(|e| ***e == add()).count(), 3);
        assert!(recorded.iter().any(|e| **e == mul()));

        let results = available_expressions(&g);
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

    /// `if`/`for cond` conditions record [`BranchGuard`]s; `&&`
    /// conditions stay a single guard expression (Go lowers no
    /// short-circuit blocks), and `branch_pruning` reports the
    /// statically-false edges.
    #[test]
    fn records_branch_guards_and_prunes_dead_edges() {
        use strata_core::dataflow::branch_pruning;

        let f = parse_str(
            "package p\n\
             func f(x int) int {\n\
             \x20flag := false\n\
             \x20n := 0\n\
             \x20if flag {\n\
             \x20\x20n = 1\n\
             \x20}\n\
             \x20for flag {\n\
             \x20\x20n = 2\n\
             \x20}\n\
             \x20if !flag {\n\
             \x20\x20n = 3\n\
             \x20}\n\
             \x20if x == 5 && flag {\n\
             \x20\x20n = 4\n\
             \x20}\n\
             \x20return n\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let guards: Vec<Expr> = g.branches.iter().map(|b| b.guard.clone()).collect();
        let is_flag = |e: &Expr| matches!(e, Expr::Var(v) if v == "flag");
        assert!(guards.iter().any(&is_flag));
        assert!(guards
            .iter()
            .any(|e| { matches!(e, Expr::Unary { op: UnOp::Not, .. }) }));
        // `x == 5 && flag` summarizes to a Binary And guard.
        assert!(guards
            .iter()
            .any(|e| { matches!(e, Expr::Binary { op: BinOp::And, .. }) }));

        let dead = branch_pruning(g);
        assert!(!dead.is_empty());
        // Every dead guard mentions `flag` — including the
        // `x == 5 && flag` conjunction, which interval analysis now
        // proves false because `flag` is the constant `false`.
        fn mentions_flag(e: &Expr) -> bool {
            let _depth = DepthGuard::enter();
            if !_depth.is_active() {
                return false;
            }
            match e {
                Expr::Var(v) => v == "flag",
                Expr::Unary { expr, .. } => mentions_flag(expr),
                Expr::Binary { lhs, rhs, .. } => mentions_flag(lhs) || mentions_flag(rhs),
                _ => false,
            }
        }
        assert!(dead.iter().all(|d| mentions_flag(&d.guard)));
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
    fn params_qualifier_and_receiver_recorded() {
        let src = "package p\n\ntype T struct{}\n\nfunc (t T) M(a int) int {\n\treturn a\n}\n\nfunc free(x int) {\n\t_ = x\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);

        let m = graph_for(&graphs, "M");
        assert_eq!(m.params, vec!["t", "a"]);
        assert_eq!(m.qualifier.as_deref(), Some("T::M"));
        assert!(m.receiver_param);

        let free = graph_for(&graphs, "free");
        assert_eq!(free.params, vec!["x"]);
        assert_eq!(free.qualifier, None);
        assert!(!free.receiver_param);
    }

    #[test]
    fn calls_and_returns_recorded() {
        let src = "package p\n\nfunc g(a, b int) int {\n\treturn a + b\n}\n\nfunc f(x int) int {\n\ty := g(1, x)\n\treturn y + 1\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let calls = all_calls(g);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].callee, "g");
        assert!(!calls[0].method);
        assert_eq!(calls[0].args.len(), 2);
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Const(ConstValue::Int(1)))
        ));
        assert!(matches!(
            calls[0].args[1],
            Some(Expr::Var(ref v)) if v == "x"
        ));

        let rets = all_returns(g);
        assert_eq!(rets.len(), 1);
        assert!(!rets[0].unit);
        assert!(matches!(rets[0].expr, Some(Expr::Binary { .. })));
    }

    #[test]
    fn selector_call_records_receiver() {
        let src = "package p\n\ntype T struct{}\n\nfunc (t T) M(a int) {}\n\nfunc f(t T) {\n\tt.M(1)\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let calls = all_calls(g);
        assert_eq!(calls.len(), 1);
        assert!(calls[0].method);
        assert_eq!(calls[0].callee, "t.M");
        assert!(matches!(
            calls[0].receiver,
            Some(Expr::Var(ref v)) if v == "t"
        ));
        assert_eq!(calls[0].args.len(), 1);
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Const(ConstValue::Int(1)))
        ));
    }

    #[test]
    fn func_literal_calls_stay_in_their_own_graph() {
        let src =
            "package p\n\nfunc g() {}\n\nfunc h() {\n\tf := func() {\n\t\tg()\n\t}\n\tf()\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let h = graph_for(&graphs, "h");
        // `f()` resolves to the literal variable — recorded as a path
        // call on `h`; `g()` inside the literal stays in the literal's
        // own (summary-excluded) graph.
        assert_eq!(all_calls(h).len(), 1);
        assert_eq!(all_calls(h)[0].callee, "f");
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<func_literal@"))
            .expect("func_literal graph");
        assert_eq!(all_calls(lit).len(), 1);
        assert_eq!(all_calls(lit)[0].callee, "g");
    }

    #[test]
    fn multi_value_and_bare_returns() {
        let src = "package p\n\nfunc pair(a, b int) (int, int) {\n\treturn a, b\n}\n\nfunc done() {\n\treturn\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);

        let pair_rets = all_returns(graph_for(&graphs, "pair"));
        assert_eq!(pair_rets.len(), 1);
        assert!(!pair_rets[0].unit);
        assert!(pair_rets[0].expr.is_none());

        let done_rets = all_returns(graph_for(&graphs, "done"));
        assert_eq!(done_rets.len(), 1);
        assert!(done_rets[0].unit);
        assert!(done_rets[0].expr.is_none());
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str("package p\n\ntype T struct{}\n\nfunc (t T) M() {}\n\nfunc f() {}\n");
        let graphs = function_graphs(&f);
        assert_eq!(
            graph_for(&graphs, "f").function_id.as_deref(),
            Some("function:t.go::f")
        );
        assert_eq!(
            graph_for(&graphs, "M").function_id.as_deref(),
            Some("function:t.go::T::M")
        );
    }
}
