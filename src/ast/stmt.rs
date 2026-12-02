use crate::ast::expr::Expr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    Let(LetStmt),
    Assign(AssignStmt),
    If(IfStmt),
    Loop(LoopStmt),
    Break,
    Return(ReturnStmt),
    Expr(ExprStmt),
    Fun(FunStmt),
}

impl Stmt {
    pub fn new_let(names: Vec<String>, init: Option<Expr>) -> Self {
        Self::Let(LetStmt { names, init })
    }

    pub fn new_assign(name: String, value: Expr) -> Self {
        Self::Assign(AssignStmt { name, value })
    }

    pub fn new_if(cond: Expr, then_block: Block, else_block: Option<Block>) -> Self {
        Self::If(IfStmt {
            cond,
            then_block,
            else_block,
        })
    }

    pub fn new_loop(body: Block) -> Self {
        Self::Loop(LoopStmt { body })
    }

    pub fn new_return(value: Option<Expr>) -> Self {
        Self::Return(ReturnStmt { value })
    }

    pub fn new_expr(expr: Expr) -> Self {
        Self::Expr(ExprStmt { expr })
    }

    pub fn new_fun(name: String, params: Vec<String>, body: Block) -> Self {
        Self::Fun(FunStmt { name, params, body })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetStmt {
    pub names: Vec<String>,
    pub init: Option<Expr>,
}

impl From<LetStmt> for Stmt {
    fn from(stmt: LetStmt) -> Self {
        Self::Let(stmt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignStmt {
    pub name: String,
    pub value: Expr,
}

impl From<AssignStmt> for Stmt {
    fn from(stmt: AssignStmt) -> Self {
        Self::Assign(stmt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprStmt {
    pub expr: Expr,
}

impl From<ExprStmt> for Stmt {
    fn from(stmt: ExprStmt) -> Self {
        Self::Expr(stmt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
}

impl Block {
    pub fn new(stmts: Vec<Stmt>) -> Self {
        Self { stmts }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfStmt {
    pub cond: Expr,
    pub then_block: Block,
    pub else_block: Option<Block>,
}

impl From<IfStmt> for Stmt {
    fn from(stmt: IfStmt) -> Self {
        Self::If(stmt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopStmt {
    pub body: Block,
}

impl From<LoopStmt> for Stmt {
    fn from(stmt: LoopStmt) -> Self {
        Self::Loop(stmt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnStmt {
    pub value: Option<Expr>,
}

impl From<ReturnStmt> for Stmt {
    fn from(stmt: ReturnStmt) -> Self {
        Self::Return(stmt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunStmt {
    pub name: String,
    pub params: Vec<String>,
    pub body: Block,
}

impl From<FunStmt> for Stmt {
    fn from(stmt: FunStmt) -> Self {
        Self::Fun(stmt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::expr::{Expr, Op};

    fn ident(name: &str) -> Expr {
        Expr::Ident(name.to_owned())
    }

    fn int(value: i64) -> Expr {
        value.into()
    }

    // The `sum` example from the proposal (Section 3.1.2):
    //
    // fun sum(n) {
    //   let i = 0;
    //   loop {
    //     if (i >= n) {
    //       break;
    //     } else {
    //       i = i + 1;
    //     }
    //   }
    //   return i;
    // }
    #[test]
    fn builds_sum_example_from_proposal() {
        let if_stmt = Stmt::new_if(
            Expr::new_binary(ident("i"), Op::Ge, ident("n")),
            Block::new(vec![Stmt::Break]),
            Some(Block::new(vec![Stmt::new_assign(
                "i".to_string(),
                Expr::new_binary(ident("i"), Op::Add, int(1)),
            )])),
        );

        let body = Block::new(vec![
            Stmt::new_let(vec!["i".to_string()], Some(int(0))),
            Stmt::new_loop(Block::new(vec![if_stmt])),
            Stmt::new_return(Some(ident("i"))),
        ]);

        let sum = Stmt::new_fun("sum".to_string(), vec!["n".to_string()], body);

        let Stmt::Fun(fun) = sum else {
            panic!("expected a function statement");
        };
        assert_eq!(fun.name, "sum");
        assert_eq!(fun.params, vec!["n".to_string()]);
        assert_eq!(fun.body.stmts.len(), 3);
        assert!(matches!(fun.body.stmts[1], Stmt::Loop(_)));
        assert_eq!(fun.body.stmts[2], Stmt::new_return(Some(ident("i"))));
    }

    #[test]
    fn let_without_initializer_and_return_without_value() {
        // let a, b;
        let Stmt::Let(decl) = Stmt::new_let(vec!["a".to_string(), "b".to_string()], None) else {
            panic!("expected a let statement");
        };
        assert_eq!(decl.names.len(), 2);
        assert_eq!(decl.init, None);

        // return;
        assert!(matches!(
            Stmt::new_return(None),
            Stmt::Return(ReturnStmt { value: None })
        ));
    }
}
