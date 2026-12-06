//! Data-flow analysis over per-function control-flow graphs.
//!
//! This is the first increment of roadmap item 1.7. It provides:
//!
//! - A language-agnostic CFG representation (`FunctionGraph`) that
//!   frontends produce from function bodies
//! - A reaching-definitions analysis (`reaching_definitions`)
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

use std::collections::{HashMap, HashSet};

/// A source position: zero-based row and column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourcePos {
    pub row: usize,
    pub col: usize,
}

/// A unique identifier for a definition site within a function.
/// Frontends assign these; they only need to be unique per function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefId(pub usize);

/// A variable definition at a program point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub id: DefId,
    /// Variable name being defined.
    pub variable: String,
    /// Where the definition occurs.
    pub pos: SourcePos,
}

/// A variable use at a program point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableUse {
    /// Variable name being used.
    pub variable: String,
    /// Where the use occurs.
    pub pos: SourcePos,
}

/// One statement inside a basic block.
///
/// Uses are observed before the statement's definitions take effect,
/// which correctly models statements like `x = x + 1` and
/// `let x = x.trim()` (RHS evaluated before the new binding exists).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Statement {
    pub uses: Vec<VariableUse>,
    pub defs: Vec<Definition>,
}

/// A basic block: an ordered statement list plus successor edges.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasicBlock {
    /// Block index into `FunctionGraph::blocks`.
    pub id: usize,
    pub statements: Vec<Statement>,
    /// Successor block indices.
    pub successors: Vec<usize>,
}

/// A function lowered to a control-flow graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionGraph {
    /// Function name (for reporting).
    pub name: String,
    /// Index of the entry block in `blocks`.
    pub entry: usize,
    /// Blocks indexed by block id.
    pub blocks: Vec<BasicBlock>,
}

/// One reaching-definitions result: which definitions of `variable`
/// may reach the use at `use_pos`.
#[derive(Debug, Clone, PartialEq, Eq)]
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
        }
    }

    fn use_(var: &str, row: usize) -> VariableUse {
        VariableUse {
            variable: var.to_string(),
            pos: pos(row),
        }
    }

    fn stmt(uses: Vec<VariableUse>, defs: Vec<Definition>) -> Statement {
        Statement { uses, defs }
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
        };
        let results = reaching_definitions(&func);
        assert_eq!(results.len(), 1);
        assert!(results[0].reaching.is_empty());
    }
}
