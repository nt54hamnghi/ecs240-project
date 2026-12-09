use std::collections::HashMap;
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};

pub mod expr;
pub mod stmt;

static NEXT_NODE_ID: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

impl NodeId {
    fn next_id() -> Self {
        Self(NEXT_NODE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl Deref for NodeId {
    type Target = usize;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug)]
pub struct Ast {
    stmts: Vec<stmt::Stmt>,
    lines: HashMap<NodeId, usize>,
}

impl Ast {
    pub fn new(stmts: Vec<stmt::Stmt>, lines: HashMap<NodeId, usize>) -> Self {
        Self { stmts, lines }
    }

    pub fn stmts(&self) -> &[stmt::Stmt] {
        self.stmts.as_slice()
    }

    /// Returns the source line associated with the given node ID.
    pub fn line(&self, id: NodeId) -> usize {
        self.lines.get(&id).copied().unwrap()
    }
}
