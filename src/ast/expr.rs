use std::rc::Rc;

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
#[cfg_attr(test, derive(PartialEq, Eq))]
pub enum Expr {
    Integer(i64),
    Boolean(bool),
    Ident(String),
    Unary(UnaryExpr),
    Binary(BinaryExpr),
    Call(CallExpr),
}

impl Expr {
    pub fn new_ident(name: impl Into<String>) -> Self {
        Self::Ident(name.into())
    }

    pub fn new_unary(op: Op, operand: Expr) -> Self {
        Self::Unary(UnaryExpr {
            op,
            operand: Rc::new(operand),
        })
    }

    pub fn new_binary(left: Expr, op: Op, right: Expr) -> Self {
        Self::Binary(BinaryExpr {
            left: Rc::new(left),
            op,
            right: Rc::new(right),
        })
    }

    pub fn new_call(callee: String, args: Vec<Expr>) -> Self {
        Self::Call(CallExpr { callee, args })
    }
}

impl From<i64> for Expr {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<bool> for Expr {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct UnaryExpr {
    pub op: Op,
    pub operand: Rc<Expr>,
}

impl From<UnaryExpr> for Expr {
    fn from(expr: UnaryExpr) -> Self {
        Self::Unary(expr)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct BinaryExpr {
    pub left: Rc<Expr>,
    pub op: Op,
    pub right: Rc<Expr>,
}

impl From<BinaryExpr> for Expr {
    fn from(expr: BinaryExpr) -> Self {
        Self::Binary(expr)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct CallExpr {
    pub callee: String,
    pub args: Vec<Expr>,
}

impl From<CallExpr> for Expr {
    fn from(expr: CallExpr) -> Self {
        Self::Call(expr)
    }
}
