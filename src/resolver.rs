use std::collections::HashMap;

use crate::ast::expr::{self, Expr, ExprKind};
use crate::ast::stmt::{self, Block, Stmt, StmtKind};
use crate::ast::{Ast, NodeId};
use crate::error::{KindContext, Located, LocationContext};

pub fn resolve(ast: &Ast) -> Result<Resolution, ErrorGroup> {
    Resolver::resolve(ast)
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unknown name '{0}'")]
    UndefinedVar(String),
    #[error("unknown name '{0}'")]
    UndefinedFun(String),
    #[error("expected '{0}' to be a function")]
    NotCallable(String),
    #[error("expected '{0}' to be a variable")]
    NotAVariable(String),
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::UndefinedVar(_) => "UndefinedVariable",
            Self::UndefinedFun(_) => "UndefinedFunction",
            Self::NotCallable(_) => "NotCallable",
            Self::NotAVariable(_) => "NotAVariable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclKind {
    Fun,
    Var,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Usage {
    used: bool,
    kind: DeclKind,
}

impl Usage {
    fn new_fun() -> Self {
        Self {
            used: false,
            kind: DeclKind::Fun,
        }
    }

    fn new_var() -> Self {
        Self {
            used: false,
            kind: DeclKind::Var,
        }
    }
}

// Maps variable names to whether they have been used.
type Scope = HashMap<String, Usage>;

// Maps local variable usages to their lexical distance.
type Resolution = HashMap<NodeId, usize>;

type ErrorGroup = crate::error::ErrorGroup<Located<Error>>;

#[derive(Debug)]
struct Resolver<'ast> {
    ast: &'ast Ast,
    globals: Scope,
    scopes: Vec<Scope>,
    resolution: Resolution,
    errors: ErrorGroup,
}

impl<'ast> Resolver<'ast> {
    fn resolve(ast: &'ast Ast) -> Result<Resolution, ErrorGroup> {
        let mut this = Self {
            ast: &ast,
            globals: HashMap::new(),
            scopes: Vec::new(),
            resolution: HashMap::new(),
            errors: ErrorGroup::new(),
        };

        // Declare all function names up front so calls
        // can refer to functions defined later.
        for s in ast.stmts() {
            if let StmtKind::Fun(fun_stmt) = s.kind() {
                this.declare_fun(&fun_stmt.name);
            }
        }

        for s in ast.stmts() {
            this.resolve_stmt(s);
        }

        if !this.errors.is_empty() {
            return Err(this.errors);
        }

        Ok(this.resolution)
    }

    fn resolve_block(&mut self, block: &Block) {
        self.enter();
        for s in block {
            self.resolve_stmt(s);
        }
        self.exit();
    }

    fn resolve_stmt(&mut self, stmt: &Stmt) {
        let id = stmt.id();
        match stmt.kind() {
            StmtKind::Let(let_stmt) => self.resolve_let_stmt(let_stmt),
            StmtKind::Assign(assign_stmt) => self.resolve_assign_stmt(assign_stmt, id),
            StmtKind::If(if_stmt) => self.resolve_if_stmt(if_stmt),
            StmtKind::Loop(loop_stmt) => self.resolve_loop_stmt(loop_stmt),
            StmtKind::Break => {}
            StmtKind::Return(return_stmt) => self.resolve_return_stmt(return_stmt),
            StmtKind::Expr(expr_stmt) => self.resolve_expr_stmt(expr_stmt),
            StmtKind::Fun(fun_stmt) => self.resolve_fun_stmt(fun_stmt),
        }
    }

    fn resolve_expr(&mut self, expr: &Expr) {
        let id = expr.id();
        match expr.kind() {
            ExprKind::Integer(_) | ExprKind::Boolean(_) => {}
            ExprKind::Ident(ident) => self.resolve_ident(ident, id),
            ExprKind::Unary(unary) => self.resolve_unary_expr(unary),
            ExprKind::Binary(binary) => self.resolve_binary_expr(binary),
            ExprKind::Call(call) => self.resolve_call_expr(call, id),
        }
    }

    fn resolve_let_stmt(&mut self, stmt: &stmt::LetStmt) {
        if let Some(expr) = &stmt.init {
            // `unwrap` is OK because there is an initializer,
            // so there must be exactly 1 name to declare.
            let name = stmt.names.last().unwrap();
            self.declare_var(name);
            self.resolve_expr(expr);
        } else {
            for name in &stmt.names {
                self.declare_var(name);
            }
        }
    }

    fn resolve_assign_stmt(&mut self, assign_stmt: &stmt::AssignStmt, id: NodeId) {
        self.resolve_expr(&assign_stmt.value);
        self.resolve_ident(&assign_stmt.name, id);
    }

    fn resolve_if_stmt(&mut self, stmt: &stmt::IfStmt) {
        self.resolve_expr(&stmt.cond);
        self.resolve_block(&stmt.then_block);
        if let Some(else_block) = &stmt.else_block {
            self.resolve_block(else_block);
        }
    }

    fn resolve_loop_stmt(&mut self, stmt: &stmt::LoopStmt) {
        self.resolve_block(&stmt.body);
    }

    fn resolve_return_stmt(&mut self, stmt: &stmt::ReturnStmt) {
        if let Some(expr) = &stmt.value {
            self.resolve_expr(expr);
        }
    }

    fn resolve_expr_stmt(&mut self, stmt: &stmt::ExprStmt) {
        self.resolve_expr(&stmt.expr);
    }

    fn resolve_fun_stmt(&mut self, stmt: &stmt::FunStmt) {
        // The function's name are declared up front at the top level.
        self.enter();
        for name in &stmt.params {
            self.declare_var(name);
        }
        for stmt in &stmt.body {
            self.resolve_stmt(stmt);
        }
        self.exit();
    }

    fn resolve_ident(&mut self, ident: &str, id: NodeId) {
        if let Some(d) = self.resolve_local(ident) {
            self.resolution.insert(id, d);
            return;
        }

        let error = match self.globals.get(ident) {
            Some(usage) if usage.kind == DeclKind::Fun => Error::NotAVariable(ident.into()),
            Some(_) => return,
            None => Error::UndefinedVar(ident.into()),
        };
        self.errors.push(error.on(self.ast.line(id)));
    }

    fn resolve_unary_expr(&mut self, expr: &expr::UnaryExpr) {
        self.resolve_expr(&expr.operand);
    }

    fn resolve_binary_expr(&mut self, expr: &expr::BinaryExpr) {
        self.resolve_expr(&expr.left);
        self.resolve_expr(&expr.right);
    }

    fn resolve_call_expr(&mut self, expr: &expr::CallExpr, id: NodeId) {
        self.resolve_callee(&expr.callee, id);
        for arg in &expr.args {
            self.resolve_expr(arg);
        }
    }

    fn current_scope(&mut self) -> &mut Scope {
        self.scopes.last_mut().unwrap_or(&mut self.globals)
    }

    fn enter(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn exit(&mut self) -> Scope {
        self.scopes.pop().unwrap()
    }

    fn declare(&mut self, name: impl Into<String>, kind: DeclKind) {
        let scope = self.current_scope();
        let usage = match kind {
            DeclKind::Fun => Usage::new_fun(),
            DeclKind::Var => Usage::new_var(),
        };
        scope.insert(name.into(), usage);
    }

    fn declare_fun(&mut self, name: impl Into<String>) {
        self.declare(name, DeclKind::Fun);
    }

    fn declare_var(&mut self, name: impl Into<String>) {
        self.declare(name, DeclKind::Var);
    }

    fn resolve_local(&mut self, name: &str) -> Option<usize> {
        let mut distance = None;
        for (i, scope) in self.scopes.iter_mut().rev().enumerate() {
            if let Some(usage) = scope.get_mut(name) {
                usage.used = true;
                distance = Some(i);
                break;
            }
        }
        distance
    }

    fn resolve_callee(&mut self, ident: &str, id: NodeId) {
        let line = self.ast.line(id);
        let err = match self.resolve_local(ident) {
            Some(_) => Error::NotCallable(ident.into()),
            None => match self.globals.get(ident) {
                Some(usage) if usage.kind == DeclKind::Var => Error::NotCallable(ident.into()),
                Some(_) => return,
                None => Error::UndefinedFun(ident.into()),
            },
        };
        self.errors.push(err.on(line));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use rstest::rstest;

    fn forward_call() {
        let ast = parse("fun f() { g(); } fun g() {}").unwrap();

        assert!(Resolver::resolve(&ast).unwrap().is_empty());
    }

    #[rstest]
    #[case::empty("")]
    #[case::global_read("let x = 1; fun f() { return x; }")]
    #[case::global_write("let x; fun f() { x = 1; }")]
    #[case::caller_local(
        "let x = 10; fun foo() { return x; } fun bar() { let x = 20; return foo(); }"
    )]
    fn no_local_distances(#[case] source: &str) {
        let ast = parse(source).unwrap();

        assert!(Resolver::resolve(&ast).unwrap().is_empty());
    }

    #[test]
    fn assignment_distances() {
        let ast = parse("fun f(x, y) { x = y; }").unwrap();
        let res = Resolver::resolve(&ast).unwrap();
        let StmtKind::Fun(fun) = ast.stmts()[0].kind() else {
            panic!("expected a function");
        };
        let assign_stmt = &fun.body[0];
        let StmtKind::Assign(assign) = assign_stmt.kind() else {
            panic!("expected an assignment");
        };

        assert_eq!(
            res,
            HashMap::from([(assign_stmt.id(), 0), (assign.value.id(), 0)])
        );
    }

    #[rstest]
    #[case::outer("fun f(x) { if (true) { return x; } }", 1)]
    #[case::shadowed("fun f(x) { if (true) { let x; return x; } }", 0)]
    fn nested_read_distance(#[case] source: &str, #[case] distance: usize) {
        let ast = parse(source).unwrap();
        let res = Resolver::resolve(&ast).unwrap();
        let StmtKind::Fun(fun) = ast.stmts()[0].kind() else {
            panic!("expected a function");
        };
        let StmtKind::If(branch) = fun.body[0].kind() else {
            panic!("expected an if statement");
        };
        let StmtKind::Return(ret) = branch.then_block.last().unwrap().kind() else {
            panic!("expected a return");
        };

        assert_eq!(
            res,
            HashMap::from([(ret.value.as_ref().unwrap().id(), distance)])
        );
    }

    #[rstest]
    #[case::later_global(
        "fun f() { return x; }\nlet x = 1;",
        &["[line 1] UndefinedVariable: unknown name 'x'"]
    )]
    #[case::block_local(
        "fun f() {\nif (true) { let x; } else { return x; }\n}",
        &["[line 2] UndefinedVariable: unknown name 'x'"]
    )]
    #[case::unknown_callee_and_arg(
        "fun f() {\nmissing(\nx);\n}",
        &[
            "[line 2] UndefinedFunction: unknown name 'missing'",
            "[line 3] UndefinedVariable: unknown name 'x'",
        ]
    )]
    #[case::global_variable_called(
        "let x;\nfun f() { x(); }",
        &["[line 2] NotCallable: expected 'x' to be a function"]
    )]
    #[case::shadowed_callee(
        "fun f() {}\nfun g(f) { f(); }",
        &["[line 2] NotCallable: expected 'f' to be a function"]
    )]
    #[case::function_used_as_variable(
        "fun f() {}\nfun g() {\nf = 1;\nreturn f;\n}",
        &[
            "[line 3] NotAVariable: expected 'f' to be a variable",
            "[line 4] NotAVariable: expected 'f' to be a variable",
        ]
    )]
    fn resolve_error(#[case] source: &str, #[case] expected: &[&str]) {
        let ast = parse(source).unwrap();
        let errors = Resolver::resolve(&ast).unwrap_err();
        let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();

        assert_eq!(messages, expected);
    }
}
