use std::rc::Rc;

use crate::ast::NodeId;

#[derive(Debug, Clone, Copy)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub enum Op {
    // Integer arithmetic operators
    Add,
    Sub,
    Mul,
    Div,
    Neg,

    // Integer comparison operators
    Eq, // ==
    Ne, // !=
    Gt, // >
    Ge, // >=
    Lt, // <
    Le, // <=

    // Boolean operators
    Not,
    And,
    Or,

    // Postfix operator
    Call,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Eq))]
pub struct Expr {
    id: NodeId,
    kind: ExprKind,
}

#[cfg(test)]
impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        // Parsed and expected nodes have independently assigned IDs.
        self.kind == other.kind
    }
}

impl Expr {
    fn new(kind: ExprKind) -> Self {
        Self {
            id: NodeId::next_id(),
            kind,
        }
    }

    pub fn id(&self) -> usize {
        *self.id
    }

    pub fn kind(&self) -> &ExprKind {
        &self.kind
    }

    pub fn into_kind(self) -> ExprKind {
        self.kind
    }

    pub fn new_integer(value: i64) -> Self {
        Expr::new(ExprKind::Integer(value))
    }

    pub fn new_bool(value: bool) -> Self {
        Self::new(ExprKind::Boolean(value))
    }

    pub fn new_ident(name: impl Into<String>) -> Self {
        Self::new(ExprKind::Ident(name.into()))
    }

    pub fn new_unary(op: Op, operand: Expr) -> Self {
        Self::new(ExprKind::Unary(UnaryExpr {
            op,
            operand: Rc::new(operand),
        }))
    }

    pub fn new_binary(left: Expr, op: Op, right: Expr) -> Self {
        Self::new(ExprKind::Binary(BinaryExpr {
            left: Rc::new(left),
            op,
            right: Rc::new(right),
        }))
    }

    pub fn new_call(callee: String, args: Vec<Expr>) -> Self {
        Self::new(ExprKind::Call(CallExpr { callee, args }))
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub enum ExprKind {
    Integer(i64),
    Boolean(bool),
    Ident(String),
    Unary(UnaryExpr),
    Binary(BinaryExpr),
    Call(CallExpr),
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct UnaryExpr {
    pub op: Op,
    pub operand: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct BinaryExpr {
    pub left: Rc<Expr>,
    pub op: Op,
    pub right: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct CallExpr {
    pub callee: String,
    pub args: Vec<Expr>,
}

impl From<i64> for Expr {
    fn from(value: i64) -> Self {
        Self::new_integer(value)
    }
}

impl From<bool> for Expr {
    fn from(value: bool) -> Self {
        Self::new_bool(value)
    }
}

impl From<UnaryExpr> for Expr {
    fn from(expr: UnaryExpr) -> Self {
        Self::new(ExprKind::Unary(expr))
    }
}

impl From<BinaryExpr> for Expr {
    fn from(expr: BinaryExpr) -> Self {
        Self::new(ExprKind::Binary(expr))
    }
}

impl From<CallExpr> for Expr {
    fn from(expr: CallExpr) -> Self {
        Self::new(ExprKind::Call(expr))
    }
}
