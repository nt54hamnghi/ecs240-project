use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

use crate::ast::expr::{Expr, ExprKind};
use crate::ast::stmt::{Block, Stmt, StmtKind};
use crate::ast::{Ast, NodeId};
use crate::error::{KindContext, Located, LocationContext};

pub fn resolve(ast: &Ast) -> Result<Resolution, ErrorGroup> {
    let mut resolver = Resolver::new(ast);
    resolver.resolve();
    if !resolver.errors.is_empty() {
        Err(resolver.errors)
    } else {
        Ok(resolver.resolution)
    }
}

pub fn analyze(ast: &Ast) -> (WarningGroup, ErrorGroup) {
    let mut resolver = Resolver::new(ast);
    resolver.resolve();
    resolver.warns.sort_by(|a, b| {
        a.line()
            .cmp(&b.line())
            .then_with(|| a.error.kind().cmp(b.error.kind()))
            .then_with(|| a.error.name().cmp(b.error.name()))
    });
    (resolver.warns, resolver.errors)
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
    #[error("expected a top-level 'main' function")]
    MissingMain,
    #[error("'main' must not declare parameters")]
    MainHasParameters,
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::UndefinedVar(_) => "UndefinedVariable",
            Self::UndefinedFun(_) => "UndefinedFunction",
            Self::NotCallable(_) => "NotCallable",
            Self::NotAVariable(_) => "NotAVariable",
            Self::MissingMain => "MissingMain",
            Self::MainHasParameters => "MainHasParameters",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Warning {
    #[error("'{0}' is already declared in this scope")]
    DuplicateDecl(String),
    #[error("'{0}' is never read")]
    UnusedVar(String),
    #[error("'{0}' is never called")]
    UnusedFun(String),
}

impl Warning {
    fn name(&self) -> &str {
        match self {
            Self::DuplicateDecl(name) | Self::UnusedVar(name) | Self::UnusedFun(name) => name,
        }
    }
}

impl KindContext for Warning {
    fn kind(&self) -> &'static str {
        match self {
            Self::DuplicateDecl(_) => "DuplicateDeclaration",
            Self::UnusedVar(_) => "UnusedVariable",
            Self::UnusedFun(_) => "UnusedFunction",
        }
    }
}

impl<'ast> Resolver<'ast> {
    fn undef_var(&self, name: impl Into<String>, id: NodeId) -> Located<Error> {
        let line = self.ast.line(id);
        Error::UndefinedVar(name.into()).on(line)
    }

    fn undef_fun(&self, name: impl Into<String>, id: NodeId) -> Located<Error> {
        let line = self.ast.line(id);
        Error::UndefinedFun(name.into()).on(line)
    }

    fn not_callable(&self, name: impl Into<String>, id: NodeId) -> Located<Error> {
        let line = self.ast.line(id);
        Error::NotCallable(name.into()).on(line)
    }

    fn not_var(&self, name: impl Into<String>, id: NodeId) -> Located<Error> {
        let line = self.ast.line(id);
        Error::NotAVariable(name.into()).on(line)
    }

    fn dup_decl(&self, name: impl Into<String>, id: NodeId) -> Located<Warning> {
        let line = self.ast.line(id);
        Warning::DuplicateDecl(name.into()).on(line)
    }

    fn unused(&self, name: &str, usage: &Usage) -> Located<Warning> {
        let line = self.ast.line(usage.id);
        let warning = match usage.kind {
            DeclKind::Var => Warning::UnusedVar(name.into()),
            DeclKind::Fun => Warning::UnusedFun(name.into()),
        };
        warning.on(line)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclKind {
    Fun,
    Var,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Usage {
    id: NodeId,
    used: bool,
    kind: DeclKind,
}

impl Usage {
    fn new_fun(id: NodeId) -> Self {
        Self {
            id,
            used: false,
            kind: DeclKind::Fun,
        }
    }

    fn new_var(id: NodeId) -> Self {
        Self {
            id,
            used: false,
            kind: DeclKind::Var,
        }
    }
}

// Maps variable names to whether they have been used.
type Scope = HashMap<String, Usage>;

// A group of located errors produced during name resolution.
type ErrorGroup = crate::error::ErrorGroup<Located<Error>>;

// A group of located warnings produced during name resolution.
type WarningGroup = crate::error::ErrorGroup<Located<Warning>>;

/// Maps local variable usages to their lexical distance.
#[derive(Debug, Clone, Default)]
pub struct Resolution(HashMap<NodeId, usize>);

impl Resolution {
    pub fn new() -> Self {
        Self(HashMap::new())
    }
}

impl Deref for Resolution {
    type Target = HashMap<NodeId, usize>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Resolution {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[derive(Debug)]
struct Resolver<'ast> {
    ast: &'ast Ast,
    globals: Scope,
    scopes: Vec<Scope>,
    resolution: Resolution,
    errors: ErrorGroup,
    warns: WarningGroup,
}

impl<'ast> Resolver<'ast> {
    fn new(ast: &'ast Ast) -> Self {
        Self {
            ast: &ast,
            globals: HashMap::new(),
            scopes: Vec::new(),
            resolution: Resolution::new(),
            errors: ErrorGroup::new(),
            warns: WarningGroup::new(),
        }
    }

    fn resolve(&mut self) {
        let stmts = self.ast.stmts();

        // Declare all function names up front so calls
        // can refer to functions defined later.
        for s in stmts {
            if let StmtKind::Fun(fun_stmt) = s.kind() {
                self.declare_fun(&fun_stmt.name, s.id());
                if fun_stmt.name == "main" && !fun_stmt.params.is_empty() {
                    let line = self.ast.line(s.id());
                    self.errors.push(Error::MainHasParameters.on(line));
                }
            }
        }

        for s in stmts {
            self.resolve_stmt(s);
        }

        if !self
            .globals
            .get("main")
            .is_some_and(|usage| usage.kind == DeclKind::Fun)
        {
            self.errors.push(Error::MissingMain.on(1));
        }

        self.check_unused_globals();
    }

    fn resolve_block(&mut self, block: &Block) {
        self.enter();
        for s in block {
            self.resolve_stmt(s);
        }
        self.exit();
    }

    fn resolve_stmt(&mut self, stmt: &Stmt) {
        match stmt.kind() {
            StmtKind::Let(_) => self.resolve_let_stmt(stmt),
            StmtKind::Assign(_) => self.resolve_assign_stmt(stmt),
            StmtKind::If(_) => self.resolve_if_stmt(stmt),
            StmtKind::Loop(_) => self.resolve_loop_stmt(stmt),
            StmtKind::Break => {}
            StmtKind::Return(_) => self.resolve_return_stmt(stmt),
            StmtKind::Expr(_) => self.resolve_expr_stmt(stmt),
            StmtKind::Fun(_) => self.resolve_fun_stmt(stmt),
        }
    }

    fn resolve_expr(&mut self, expr: &Expr) {
        match expr.kind() {
            ExprKind::Integer(_) | ExprKind::Boolean(_) => {}
            ExprKind::Ident(_) => self.resolve_ident(expr),
            ExprKind::Unary(_) => self.resolve_unary_expr(expr),
            ExprKind::Binary(_) => self.resolve_binary_expr(expr),
            ExprKind::Call(_) => self.resolve_call_expr(expr),
        }
    }

    fn resolve_let_stmt(&mut self, stmt: &Stmt) {
        let (id, stmt) = stmt.unwrap_let();
        if let Some(expr) = &stmt.init {
            // `unwrap` is OK because there is an initializer,
            // so there must be exactly 1 name to declare.
            let name = stmt.names.last().unwrap();
            self.resolve_expr(expr);
            self.declare_var(name, id);
        } else {
            for name in &stmt.names {
                self.declare_var(name, id);
            }
        }
    }

    fn resolve_assign_stmt(&mut self, stmt: &Stmt) {
        let (id, stmt) = stmt.unwrap_assign();
        self.resolve_expr(&stmt.value);
        self.resolve_var(&stmt.name, id, false);
    }

    fn resolve_if_stmt(&mut self, stmt: &Stmt) {
        let (_, stmt) = stmt.unwrap_if();
        self.resolve_expr(&stmt.cond);
        self.resolve_block(&stmt.then_block);
        if let Some(else_block) = &stmt.else_block {
            self.resolve_block(else_block);
        }
    }

    fn resolve_loop_stmt(&mut self, stmt: &Stmt) {
        let (_, stmt) = stmt.unwrap_loop();
        self.resolve_block(&stmt.body);
    }

    fn resolve_return_stmt(&mut self, stmt: &Stmt) {
        let (_, stmt) = stmt.unwrap_return();
        if let Some(expr) = &stmt.value {
            self.resolve_expr(expr);
        }
    }

    fn resolve_expr_stmt(&mut self, stmt: &Stmt) {
        let (_, stmt) = stmt.unwrap_expr();
        self.resolve_expr(&stmt.expr);
    }

    fn resolve_fun_stmt(&mut self, stmt: &Stmt) {
        let (id, stmt) = stmt.unwrap_fun();
        // The function's name are declared up front at the top level.
        self.enter();
        for name in &stmt.params {
            self.declare_var(name, id);
        }
        for stmt in &stmt.body {
            self.resolve_stmt(stmt);
        }
        self.exit();
    }

    fn resolve_ident(&mut self, expr: &Expr) {
        let (id, ident) = expr.unwrap_ident();
        self.resolve_var(ident, id, true);
    }

    fn resolve_var(&mut self, ident: &str, id: NodeId, is_read: bool) {
        if let Some(d) = self.resolve_local(ident, is_read) {
            self.resolution.insert(id, d);
            return;
        }

        let error = match self.globals.get_mut(ident) {
            Some(usage) if usage.kind == DeclKind::Fun => self.not_var(ident, id),
            Some(usage) => {
                usage.used |= is_read;
                return;
            }
            None => self.undef_var(ident, id),
        };
        self.errors.push(error);
    }

    fn resolve_unary_expr(&mut self, expr: &Expr) {
        let (_, expr) = expr.unwrap_unary();
        self.resolve_expr(&expr.operand);
    }

    fn resolve_binary_expr(&mut self, expr: &Expr) {
        let (_, expr) = expr.unwrap_binary();
        self.resolve_expr(&expr.left);
        self.resolve_expr(&expr.right);
    }

    fn resolve_call_expr(&mut self, expr: &Expr) {
        let (id, expr) = expr.unwrap_call();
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
        self.check_unused();
        self.scopes.pop().unwrap()
    }

    fn declare(&mut self, name: &str, kind: DeclKind, id: NodeId) {
        let usage = match kind {
            DeclKind::Fun => Usage::new_fun(id),
            DeclKind::Var => Usage::new_var(id),
        };
        if self.current_scope().insert(name.into(), usage).is_some() {
            let warning = self.dup_decl(name, id);
            self.warns.push(warning);
        }
    }

    fn declare_fun(&mut self, name: &str, id: NodeId) {
        self.declare(name, DeclKind::Fun, id);
    }

    fn declare_var(&mut self, name: &str, id: NodeId) {
        self.declare(name, DeclKind::Var, id);
    }

    fn resolve_local(&mut self, name: &str, is_read: bool) -> Option<usize> {
        let mut distance = None;
        for (i, scope) in self.scopes.iter_mut().rev().enumerate() {
            if let Some(usage) = scope.get_mut(name) {
                usage.used |= is_read;
                distance = Some(i);
                break;
            }
        }
        distance
    }

    fn resolve_callee(&mut self, ident: &str, id: NodeId) {
        let err = match self.resolve_local(ident, true) {
            Some(_) => self.not_callable(ident, id),
            None => match self.globals.get_mut(ident) {
                Some(usage) if usage.kind == DeclKind::Var => self.not_callable(ident, id),
                Some(usage) => {
                    usage.used = true;
                    return;
                }
                None => self.undef_fun(ident, id),
            },
        };
        self.errors.push(err);
    }

    fn check_unused(&mut self) {
        let mut warns = Vec::new();
        let scope: &HashMap<String, Usage> = self.scopes.last().unwrap();
        for (name, usage) in scope {
            if !usage.used {
                warns.push(self.unused(name, usage));
            }
        }
        self.warns.extend(warns);
    }

    fn check_unused_globals(&mut self) {
        let mut warns = Vec::new();
        for (name, usage) in &self.globals {
            if !usage.used {
                warns.push(self.unused(name, usage));
            }
        }
        self.warns.extend(warns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use rstest::rstest;

    fn forward_call() {
        let ast = parse("fun main() { g(); } fun g() {}").unwrap();

        assert!(resolve(&ast).unwrap().is_empty());
    }

    #[rstest]
    #[case::empty_main("fun main() {}")]
    #[case::global_read("let x = 1; fun main() { return x; }")]
    #[case::global_write("let x; fun main() { x = 1; }")]
    #[case::caller_local(
        "let x = 10; fun foo() { return x; } fun main() { let x = 20; return foo(); }"
    )]
    fn no_local_distances(#[case] source: &str) {
        let ast = parse(source).unwrap();

        assert!(resolve(&ast).unwrap().is_empty());
    }

    #[test]
    fn assignment_distances() {
        let ast = parse("fun f(x, y) { x = y; } fun main() {}").unwrap();
        let res_map = resolve(&ast).unwrap();
        let StmtKind::Fun(fun) = ast.stmts()[0].kind() else {
            panic!("expected a function");
        };
        let assign_stmt = &fun.body[0];
        let StmtKind::Assign(assign) = assign_stmt.kind() else {
            panic!("expected an assignment");
        };

        assert_eq!(
            res_map.0,
            HashMap::from([(assign_stmt.id(), 0), (assign.value.id(), 0)])
        );
    }

    #[rstest]
    #[case::outer("fun f(x) { if (true) { return x; } } fun main() {}", 1)]
    #[case::shadowed("fun f(x) { if (true) { let x; return x; } } fun main() {}", 0)]
    fn nested_read_distance(#[case] source: &str, #[case] distance: usize) {
        let ast = parse(source).unwrap();
        let res_map = resolve(&ast).unwrap();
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
            res_map.0,
            HashMap::from([(ret.value.as_ref().unwrap().id(), distance)])
        );
    }

    #[rstest]
    #[case::empty_program("", &["[line 1] MissingMain: expected a top-level 'main' function"])]
    #[case::main_variable(
        "let main = 1; fun f() {}",
        &["[line 1] MissingMain: expected a top-level 'main' function"]
    )]
    #[case::shadowed_main(
        "fun main() {} let main = 1;",
        &["[line 1] MissingMain: expected a top-level 'main' function"]
    )]
    #[case::main_with_parameters(
        "fun helper() {}\nfun main(x) { return x; }",
        &["[line 2] MainHasParameters: 'main' must not declare parameters"]
    )]
    #[case::later_global(
        "fun main() { return x; }\nlet x = 1;",
        &["[line 1] UndefinedVariable: unknown name 'x'"]
    )]
    #[case::block_local(
        "fun main() {\nif (true) { let x; } else { return x; }\n}",
        &["[line 2] UndefinedVariable: unknown name 'x'"]
    )]
    #[case::unknown_callee_and_arg(
        "fun main() {\nmissing(\nx);\n}",
        &[
            "[line 2] UndefinedFunction: unknown name 'missing'",
            "[line 3] UndefinedVariable: unknown name 'x'",
        ]
    )]
    #[case::global_variable_called(
        "let x;\nfun main() { x(); }",
        &["[line 2] NotCallable: expected 'x' to be a function"]
    )]
    #[case::shadowed_callee(
        "fun f() {}\nfun g(f) { f(); }\nfun main() {}",
        &["[line 2] NotCallable: expected 'f' to be a function"]
    )]
    #[case::function_used_as_variable(
        "fun f() {}\nfun main() {\nf = 1;\nreturn f;\n}",
        &[
            "[line 3] NotAVariable: expected 'f' to be a variable",
            "[line 4] NotAVariable: expected 'f' to be a variable",
        ]
    )]
    fn resolve_error(#[case] source: &str, #[case] expected: &[&str]) {
        let ast = parse(source).unwrap();
        let errors = resolve(&ast).unwrap_err();
        let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();

        assert_eq!(messages, expected);
    }

    #[rstest]
    #[case::local(
        "fun main() {\nlet x = 1;\nlet x = 2;\nreturn x;\n}",
        &["[line 3] DuplicateDeclaration: 'x' is already declared in this scope"]
    )]
    #[case::parameter(
        "fun f(x) {\nlet x;\n}\nfun main() {}",
        &["[line 2] DuplicateDeclaration: 'x' is already declared in this scope"]
    )]
    #[case::function(
        "fun f() {}\nfun f() {}\nfun main() {}",
        &["[line 2] DuplicateDeclaration: 'f' is already declared in this scope"]
    )]
    #[case::shadowing("fun f(x) { if (true) { let x; return x; } } fun main() {}", &[])]
    fn duplicate_decl(#[case] source: &str, #[case] expected: &[&str]) {
        let ast = parse(source).unwrap();
        let (warns, errors) = analyze(&ast);
        let messages: Vec<_> = warns
            .iter()
            .filter(|warn| matches!(&warn.error, Warning::DuplicateDecl(_)))
            .map(ToString::to_string)
            .collect();

        assert_eq!(messages, expected);
        assert!(errors.is_empty());
    }

    #[rstest]
    #[case::local_write(
        "fun main() {\nlet x;\nx = 1;\n}",
        &[
            "[line 1] UnusedFunction: 'main' is never called",
            "[line 2] UnusedVariable: 'x' is never read",
        ]
    )]
    #[case::global_write(
        "let x;\nfun main() { x = 1; }",
        &[
            "[line 1] UnusedVariable: 'x' is never read",
            "[line 2] UnusedFunction: 'main' is never called",
        ]
    )]
    #[case::read_then_write(
        "fun f(x) { x; x = 1; }\nfun main() {}",
        &[
            "[line 1] UnusedFunction: 'f' is never called",
            "[line 2] UnusedFunction: 'main' is never called",
        ]
    )]
    #[case::global_read_and_call(
        "let x = 1;\nfun main() { g(x); }\nfun g(a) { return a; }",
        &["[line 2] UnusedFunction: 'main' is never called"]
    )]
    fn unused(#[case] source: &str, #[case] expected: &[&str]) {
        let ast = parse(source).unwrap();
        let (warns, errors) = analyze(&ast);
        let messages: Vec<_> = warns.iter().map(ToString::to_string).collect();

        assert_eq!(messages, expected);
        assert!(errors.is_empty());
    }

    #[test]
    fn failed_call_counts_as_use() {
        let ast = parse("fun main() {\nlet x = 1;\nx();\n}").unwrap();
        let (warns, errors) = analyze(&ast);
        let messages: Vec<_> = warns.iter().map(ToString::to_string).collect();

        assert_eq!(
            messages,
            ["[line 1] UnusedFunction: 'main' is never called"]
        );
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].to_string(),
            "[line 3] NotCallable: expected 'x' to be a function"
        );
    }

    #[test]
    fn warning_order() {
        let ast = parse("let z, a;\nfun main() { let y; let y; }\nlet b;").unwrap();
        let (warns, errors) = analyze(&ast);
        let messages: Vec<_> = warns.iter().map(ToString::to_string).collect();

        assert_eq!(
            messages,
            [
                "[line 1] UnusedVariable: 'a' is never read",
                "[line 1] UnusedVariable: 'z' is never read",
                "[line 2] DuplicateDeclaration: 'y' is already declared in this scope",
                "[line 2] UnusedFunction: 'main' is never called",
                "[line 2] UnusedVariable: 'y' is never read",
                "[line 3] UnusedVariable: 'b' is never read",
            ]
        );
        assert!(errors.is_empty());
    }
}
