//! Interprocedural parameter/return constant summaries (roadmap
//! 2D/D4).
//!
//! [`compute_summaries`] runs a context-insensitive constant analysis
//! over a set of [`FunctionGraph`]s: each function's parameters are
//! summarized by joining the constant arguments observed at every
//! resolved call site, and its return value is the join of every
//! recorded [`ReturnValue`] evaluated under an environment seeded with
//! those parameter summaries. The two directions are iterated to a
//! fixpoint because callees feed callers' observations and callers'
//! arguments feed callees' parameter summaries.
//!
//! # Resolution and precision
//!
//! Call targets are supplied by the caller through `resolve`, which
//! maps a `(caller index, CallRecord)` pair to a callee index —
//! typically backed by the crate call graph. Unresolved calls
//! contribute nothing. Call *results* are not bound back to caller
//! variables (the CFG records calls separately from definitions), so
//! constant information flows into callees through arguments but does
//! not flow back out through return values at call sites; summaries
//! describe each function in isolation.
//!
//! A [`SummaryVal::Unknown`] parameter means no resolved call site
//! supplied that position; [`SummaryVal::NonConst`] means observed
//! arguments (or return operands) disagreed or were not constants.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::dataflow::{
    const_transfer, CallRecord, ConstLat, ConstValue, FunctionGraph, ReturnValue,
};

/// A summary lattice value: `Unknown` (no observations), `Const`
/// (every observation agreed on one constant), or `NonConst`
/// (observations disagreed or were not constants).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum SummaryVal {
    /// No observations recorded.
    Unknown,
    /// Every observation evaluated to this constant.
    Const(ConstValue),
    /// Observations disagreed or at least one was not a constant.
    NonConst,
}

impl SummaryVal {
    /// Join an observation into `self`; `Unknown` is the identity.
    fn join(&mut self, other: SummaryVal) {
        *self = match (&*self, other) {
            (SummaryVal::Unknown, v) => v,
            (cur @ SummaryVal::Const(_), SummaryVal::Unknown) => cur.clone(),
            (cur @ SummaryVal::NonConst, SummaryVal::Unknown) => cur.clone(),
            (SummaryVal::Const(a), SummaryVal::Const(b)) if *a == b => SummaryVal::Const(a.clone()),
            _ => SummaryVal::NonConst,
        };
    }

    /// Evaluate an optional expression against an environment.
    fn of(expr: &Option<crate::dataflow::Expr>, env: &HashMap<String, ConstLat>) -> SummaryVal {
        match expr {
            Some(e) => match e.eval(env) {
                Some(c) => SummaryVal::Const(c),
                None => SummaryVal::NonConst,
            },
            None => SummaryVal::NonConst,
        }
    }
}

/// Parameter/return constant summary for one function.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FunctionSummary {
    /// Function name as recorded in the CFG.
    pub name: String,
    /// Entity qualifier matching call-graph entity ids, when known.
    pub qualifier: Option<String>,
    /// Positional parameter summaries; empty for parameterless
    /// functions. `Unknown` entries mean no call site supplied a
    /// constant for that position.
    pub params: Vec<SummaryVal>,
    /// Joined summary of all recorded return values. `Unknown` means
    /// the function recorded no return operands (e.g. a `-> ()`
    /// function whose CFG has no tail expression or `return`s).
    pub returns: SummaryVal,
}

/// Compute interprocedural constant summaries for `graphs`.
///
/// `resolve(caller_index, call)` returns the index of the callee
/// graph for a recorded call, or `None` when the call cannot be
/// resolved. Iterates parameter observations and return evaluations
/// to a fixpoint (bounded by `graphs.len() + 4` rounds, which covers
/// call chains of any depth since unresolved-depth cycles collapse
/// to `NonConst`); stops early when summaries stabilize.
pub fn compute_summaries(
    graphs: &[FunctionGraph],
    resolve: &dyn Fn(usize, &CallRecord) -> Option<usize>,
) -> Vec<FunctionSummary> {
    let n = graphs.len();
    let mut summaries: Vec<FunctionSummary> = graphs
        .iter()
        .map(|g| FunctionSummary {
            name: g.name.clone(),
            qualifier: g.qualifier.clone(),
            params: vec![SummaryVal::Unknown; g.params.len()],
            returns: SummaryVal::Unknown,
        })
        .collect();

    // One extra round beyond the longest possible call chain lets a
    // callee's refined parameters feed its own return summary.
    let max_rounds = n.saturating_add(4).max(4);
    for _ in 0..max_rounds {
        let mut obs_params: Vec<Vec<SummaryVal>> = graphs
            .iter()
            .map(|g| vec![SummaryVal::Unknown; g.params.len()])
            .collect();
        let mut obs_returns = vec![SummaryVal::Unknown; n];

        for (i, graph) in graphs.iter().enumerate() {
            analyze_function(
                i,
                graph,
                &summaries,
                resolve,
                &mut obs_params,
                &mut obs_returns[i],
            );
        }

        let mut changed = false;
        for (i, s) in summaries.iter_mut().enumerate() {
            for (slot, new) in s.params.iter_mut().zip(obs_params[i].iter()) {
                if *slot != *new {
                    *slot = new.clone();
                    changed = true;
                }
            }
            if s.returns != obs_returns[i] {
                s.returns = obs_returns[i].clone();
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    summaries
}

/// Run one function's environment propagation under the current
/// parameter summaries, recording call-argument observations into
/// `obs_params` and joining return operands into `returns_obs`.
fn analyze_function(
    caller: usize,
    func: &FunctionGraph,
    summaries: &[FunctionSummary],
    resolve: &dyn Fn(usize, &CallRecord) -> Option<usize>,
    obs_params: &mut [Vec<SummaryVal>],
    returns_obs: &mut SummaryVal,
) {
    // predecessors
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
    for block in &func.blocks {
        for &succ in &block.successors {
            if succ < preds.len() {
                preds[succ].push(block.id);
            }
        }
    }

    // Blocks unreachable from the entry never execute.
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

    // Entry environment: parameters seeded from their current
    // summaries (`Const` only — `NonConst`/`Unknown` stay absent,
    // which the parameter definitions then map to `Overdefined`).
    let mut seed: HashMap<String, ConstLat> = HashMap::new();
    for (name, val) in func.params.iter().zip(&summaries[caller].params) {
        if let SummaryVal::Const(c) = val {
            seed.insert(name.clone(), ConstLat::Const(c.clone()));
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
            let mut new_in: HashMap<String, ConstLat> = if block.id == func.entry {
                seed.clone()
            } else {
                HashMap::new()
            };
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

    // Replay each reachable block, observing call arguments and
    // return operands against the pre-statement environment.
    for block in &func.blocks {
        if !reachable[block.id] {
            continue;
        }
        let mut env = ins[block.id].clone();
        for stmt in &block.statements {
            observe_statement(caller, stmt, &env, resolve, obs_params, returns_obs);
            for def in &stmt.defs {
                env.insert(def.variable.clone(), const_transfer(def, &env));
            }
        }
    }
}

/// Evaluate one statement's calls and returns against `env`, joining
/// observations into the accumulators.
fn observe_statement(
    caller: usize,
    stmt: &crate::dataflow::Statement,
    env: &HashMap<String, ConstLat>,
    resolve: &dyn Fn(usize, &CallRecord) -> Option<usize>,
    obs_params: &mut [Vec<SummaryVal>],
    returns_obs: &mut SummaryVal,
) {
    for call in &stmt.calls {
        let Some(callee) = resolve(caller, call) else {
            continue;
        };
        if callee >= obs_params.len() {
            continue;
        }
        // Effective positional arguments: a method call's receiver
        // occupies position 0 (the `self` parameter).
        let args: Vec<&Option<crate::dataflow::Expr>> = if call.method {
            std::iter::once(&call.receiver)
                .chain(call.args.iter())
                .collect()
        } else {
            call.args.iter().collect()
        };
        for (p, arg) in args.into_iter().enumerate() {
            let Some(slot) = obs_params[callee].get_mut(p) else {
                break;
            };
            slot.join(SummaryVal::of(arg, env));
        }
    }
    for rv in &stmt.returns {
        returns_obs.join(return_val(rv, env));
    }
}

/// Evaluate a [`ReturnValue`]; a missing operand is `NonConst`
/// (returns a value that is not a known constant — including `()`).
fn return_val(rv: &ReturnValue, env: &HashMap<String, ConstLat>) -> SummaryVal {
    SummaryVal::of(&rv.expr, env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow::{BasicBlock, DefId, DefValue, Definition, Expr, SourcePos, Statement};

    fn pos(row: usize) -> SourcePos {
        SourcePos { row, col: 0 }
    }

    fn def(id: usize, var: &str, row: usize, value: Option<DefValue>) -> Definition {
        Definition {
            id: DefId(id),
            variable: var.to_string(),
            pos: pos(row),
            value,
            rhs_is_call: false,
            uninitialized: false,
        }
    }

    /// `fn f(x) { return x + 1 }` as a single-block CFG.
    fn param_fn(name: &str, param: &str) -> FunctionGraph {
        FunctionGraph {
            name: name.to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![
                    Statement {
                        defs: vec![def(0, param, 0, Some(DefValue::Var(param.to_string())))],
                        ..Default::default()
                    },
                    Statement {
                        returns: vec![ReturnValue {
                            expr: Some(Expr::Binary {
                                op: crate::dataflow::BinOp::Add,
                                lhs: Box::new(Expr::Var(param.to_string())),
                                rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                            }),
                            unit: false,
                            pos: pos(1),
                        }],
                        ..Default::default()
                    },
                ],
                successors: vec![],
            }],
            params: vec![param.to_string()],
            ..Default::default()
        }
    }

    #[test]
    fn param_flows_through_call_to_return() {
        // callee: fn f(x) { return x + 1 }
        // caller: fn g() { f(41) }  — call recorded, arg is Const(41)
        let callee = param_fn("f", "x");
        let caller = FunctionGraph {
            name: "g".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![Statement {
                    calls: vec![CallRecord {
                        callee: "f".to_string(),
                        method: false,
                        receiver: None,
                        args: vec![Some(Expr::Const(ConstValue::Int(41)))],
                        pos: pos(0),
                    }],
                    ..Default::default()
                }],
                successors: vec![],
            }],
            ..Default::default()
        };
        let graphs = vec![callee, caller];
        let summaries = compute_summaries(&graphs, &|caller, _call| (caller == 1).then_some(0));
        assert_eq!(
            summaries[0].params,
            vec![SummaryVal::Const(ConstValue::Int(41))]
        );
        assert_eq!(summaries[0].returns, SummaryVal::Const(ConstValue::Int(42)));
    }

    #[test]
    fn conflicting_args_make_param_nonconst() {
        let callee = param_fn("f", "x");
        let caller = |lit: i64| FunctionGraph {
            name: "g".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![Statement {
                    calls: vec![CallRecord {
                        callee: "f".to_string(),
                        method: false,
                        receiver: None,
                        args: vec![Some(Expr::Const(ConstValue::Int(lit)))],
                        pos: pos(0),
                    }],
                    ..Default::default()
                }],
                successors: vec![],
            }],
            ..Default::default()
        };
        let graphs = vec![callee, caller(1), caller(2)];
        let summaries = compute_summaries(&graphs, &|caller, _| (caller > 0).then_some(0));
        assert_eq!(summaries[0].params, vec![SummaryVal::NonConst]);
        assert_eq!(summaries[0].returns, SummaryVal::NonConst);
    }

    #[test]
    fn uncalled_function_params_stay_unknown() {
        let g = param_fn("f", "x");
        let summaries = compute_summaries(&[g], &|_, _| None);
        assert_eq!(summaries[0].params, vec![SummaryVal::Unknown]);
        assert_eq!(summaries[0].returns, SummaryVal::NonConst);
    }
}
