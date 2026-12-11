use crate::ast::NodeId;
use crate::ast::expr::Expr;

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Eq))]
pub struct Stmt {
    id: NodeId,
    kind: StmtKind,
}

#[cfg(test)]
impl PartialEq for Stmt {
    fn eq(&self, other: &Self) -> bool {
        // Parsed and expected nodes have independently assigned IDs.
        self.kind == other.kind
    }
}

pub type Block = Vec<Stmt>;

impl Stmt {
    fn new(kind: StmtKind) -> Self {
        Self {
            id: NodeId::next_id(),
            kind,
        }
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn kind(&self) -> &StmtKind {
        &self.kind
    }

    pub fn new_let(names: Vec<String>, init: Option<Expr>) -> Self {
        Self::new(StmtKind::Let(LetStmt { names, init }))
    }

    pub fn new_assign(name: String, value: Expr) -> Self {
        Self::new(StmtKind::Assign(AssignStmt { name, value }))
    }

    pub fn new_if(cond: Expr, then_block: Block, else_block: Option<Block>) -> Self {
        Self::new(StmtKind::If(IfStmt {
            cond,
            then_block,
            else_block,
        }))
    }

    pub fn new_loop(body: Block) -> Self {
        Self::new(StmtKind::Loop(LoopStmt { body }))
    }

    pub fn new_break() -> Self {
        Self::new(StmtKind::Break)
    }

    pub fn new_return(value: Option<Expr>) -> Self {
        Self::new(StmtKind::Return(ReturnStmt { value }))
    }

    pub fn new_expr(expr: Expr) -> Self {
        Self::new(StmtKind::Expr(ExprStmt { expr }))
    }

    pub fn new_fun(name: String, params: Vec<String>, body: Block) -> Self {
        Self::new(StmtKind::Fun(FunStmt { name, params, body }))
    }

    /// Returns the node ID and the borrowed let statement.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::Let`].
    pub fn unwrap_let(&self) -> (NodeId, &LetStmt) {
        let StmtKind::Let(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }

    /// Returns the node ID and the borrowed assignment.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::Assign`].
    pub fn unwrap_assign(&self) -> (NodeId, &AssignStmt) {
        let StmtKind::Assign(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }

    /// Returns the node ID and the borrowed if statement.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::If`].
    pub fn unwrap_if(&self) -> (NodeId, &IfStmt) {
        let StmtKind::If(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }

    /// Returns the node ID and the borrowed loop statement.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::Loop`].
    pub fn unwrap_loop(&self) -> (NodeId, &LoopStmt) {
        let StmtKind::Loop(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }

    /// Returns the node ID and the borrowed return statement.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::Return`].
    pub fn unwrap_return(&self) -> (NodeId, &ReturnStmt) {
        let StmtKind::Return(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }

    /// Returns the node ID and the borrowed expression statement.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::Expr`].
    pub fn unwrap_expr(&self) -> (NodeId, &ExprStmt) {
        let StmtKind::Expr(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }

    /// Returns the node ID and the borrowed function declaration.
    ///
    /// # Panics
    /// Panics if the kind differs from [`StmtKind::Fun`].
    pub fn unwrap_fun(&self) -> (NodeId, &FunStmt) {
        let StmtKind::Fun(stmt) = &self.kind else {
            panic!();
        };
        (self.id, stmt)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub enum StmtKind {
    Let(LetStmt),
    Assign(AssignStmt),
    If(IfStmt),
    Loop(LoopStmt),
    Break,
    Return(ReturnStmt),
    Expr(ExprStmt),
    Fun(FunStmt),
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct LetStmt {
    pub names: Vec<String>,
    pub init: Option<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct AssignStmt {
    pub name: String,
    pub value: Expr,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct ExprStmt {
    pub expr: Expr,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct IfStmt {
    pub cond: Expr,
    pub then_block: Block,
    pub else_block: Option<Block>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct LoopStmt {
    pub body: Block,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct ReturnStmt {
    pub value: Option<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct FunStmt {
    pub name: String,
    pub params: Vec<String>,
    pub body: Block,
}

impl From<LetStmt> for Stmt {
    fn from(stmt: LetStmt) -> Self {
        Self::new(StmtKind::Let(stmt))
    }
}

impl From<AssignStmt> for Stmt {
    fn from(stmt: AssignStmt) -> Self {
        Self::new(StmtKind::Assign(stmt))
    }
}

impl From<ExprStmt> for Stmt {
    fn from(stmt: ExprStmt) -> Self {
        Self::new(StmtKind::Expr(stmt))
    }
}

impl From<IfStmt> for Stmt {
    fn from(stmt: IfStmt) -> Self {
        Self::new(StmtKind::If(stmt))
    }
}

impl From<LoopStmt> for Stmt {
    fn from(stmt: LoopStmt) -> Self {
        Self::new(StmtKind::Loop(stmt))
    }
}

impl From<ReturnStmt> for Stmt {
    fn from(stmt: ReturnStmt) -> Self {
        Self::new(StmtKind::Return(stmt))
    }
}

impl From<FunStmt> for Stmt {
    fn from(stmt: FunStmt) -> Self {
        Self::new(StmtKind::Fun(stmt))
    }
}
