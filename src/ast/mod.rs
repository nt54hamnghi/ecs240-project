use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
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

#[derive(Debug, Clone, Default)]
pub struct SourceLines(HashMap<NodeId, usize>);

impl SourceLines {
    pub fn new() -> Self {
        Self(HashMap::new())
    }
}

impl Deref for SourceLines {
    type Target = HashMap<NodeId, usize>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for SourceLines {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

type Stmt = Rc<stmt::Stmt>;

#[derive(Debug)]
pub struct Ast {
    stmts: Vec<Stmt>,
    lines: SourceLines,
}

impl Ast {
    pub fn new(stmts: Vec<Stmt>, lines: HashMap<NodeId, usize>) -> Self {
        Self {
            stmts,
            lines: SourceLines(lines),
        }
    }

    pub fn stmts(&self) -> &[Rc<stmt::Stmt>] {
        self.stmts.as_slice()
    }

    /// Returns the source line associated with the given node ID.
    pub fn line(&self, id: NodeId) -> usize {
        self.lines.get(&id).copied().unwrap()
    }

    /// Consumes the AST and returns its statements and source line mappings.
    pub fn into_parts(self) -> (Vec<Stmt>, SourceLines) {
        (self.stmts, self.lines)
    }
}
