use crate::ast::Ast;
use crate::ast::stmt::{Block, Stmt, StmtKind};
use crate::error::{ErrorGroup, KindContext, Located, LocationContext};
use crate::ast::expr::{Expr, ExprKind};

pub fn check(ast: &Ast) -> ErrorGroup<Located<LoopWithoutBreak>> {
    let mut checker = Checker::new();
    checker.check(ast);
    checker.diagnostics
}

#[derive(Debug, thiserror::Error)]
#[error("loop has no 'break' targeting it")]
pub struct LoopWithoutBreak;

impl KindContext for LoopWithoutBreak {
    fn kind(&self) -> &'static str {
        "LoopWithoutBreak"
    }
}

#[derive(Debug)]
pub struct Checker {
    diagnostics: ErrorGroup<Located<LoopWithoutBreak>>,
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

impl Checker {
    pub fn new() -> Self {
        Self {
            diagnostics: ErrorGroup::new(),
        }
    }

    fn check(&mut self, ast: &Ast) {
        for stmt in ast.stmts() {
            self.check_stmt(ast, stmt);
        }
    }

    fn check_stmt(&mut self, ast: &Ast, stmt: &Stmt) {
        match stmt.kind() {
            StmtKind::Fun(fun) => self.check_block(ast, &fun.body),
            StmtKind::If(branch) => {
                self.check_block(ast, &branch.then_block);
                if let Some(block) = &branch.else_block {
                    self.check_block(ast, block);
                }
            }
            StmtKind::Loop(loop_stmt) => {
                if !contains_break(&loop_stmt.body) {
                    self.diagnostics
                        .push(LoopWithoutBreak.on(ast.line(stmt.id())));
                }
                self.check_block(ast, &loop_stmt.body);
            }
            _ => {}
        }
    }

    // Check expression
    fn check_expr(&mut self, expr: &Expr) {
        match expr.kind() {
            ExprKind::Integer(_) => {}

            ExprKind::Boolean(_) => {}

            ExprKind::Character(_) => {}

            ExprKind::Ident(name) => {
                if let Some(info) = self.local_variables.get_mut(name) {
                    info.used = true;
                } else if let Some(info) = self.global_variables.get_mut(name) {
                    info.used = true;
                } else {
                    self.diagnostics.push(Diagnostic::error(format!(
                        "Variable '{}' is used but not declared.",
                        name
                    )));
                }
            }

            ExprKind::Unary(unary_expr) => {
                self.check_expr(&unary_expr.operand);
            }

            ExprKind::Binary(binary_expr) => {
                // Check left and right operand
                self.check_expr(&binary_expr.left);
                self.check_expr(&binary_expr.right);
            }

            ExprKind::Call(call_expr) => {
                // Track function usage
                self.used_functions.insert(call_expr.callee.clone());

                // Check arity
                // Determine expected argument count
                let expected = if call_expr.callee == "repeat" {
                    Some(2)
                } else {
                    self.functions.get(&call_expr.callee).copied()
                };

                if let Some(expected) = expected {
                    if expected != call_expr.args.len() {
                        self.diagnostics.push(Diagnostic::error(format!(
                            "Function '{}' expects {} arguments, but received {}.",
                            call_expr.callee,
                            expected,
                            call_expr.args.len()
                        )));
                    }
                }

                // Check arguments
                for arg in &call_expr.args {
                    self.check_expr(arg);
                }
            }
        }
    }

    // Starting point of the ast checking
    pub fn check_program(&mut self, program: &[Stmt]) {
        // Collect functions
        self.collect_functions(program);

        // Check all statements in program
        for stmt in program {
            self.check_stmt(stmt);
        }

        // Check for unused
        self.check_unused_functions();
        self.check_unused_global_variables();
    }

    fn check_unused_functions(&mut self) {
        for name in self.functions.keys() {
            if name != "main" && !self.used_functions.contains(name) {
                self.diagnostics.push(Diagnostic::warning(format!(
                    "Function '{}' is declared but never used.",
                    name
                )));
            }
        }
    }

    fn check_unused_local_variables(&mut self) {
        for (name, info) in &self.local_variables {
            if !info.used {
                if info.is_parameter {
                    // Generate warning for unused parameter
                    self.diagnostics.push(Diagnostic::warning(format!(
                        "Parameter '{}' is declared but never used.",
                        name
                    )));
                } else {
                    // Generate warning for unused local variable
                    self.diagnostics.push(Diagnostic::warning(format!(
                        "Local variable '{}' is declared but never used.",
                        name
                    )));
                }
            }
        }
    }

    fn check_unused_global_variables(&mut self) {
        for (name, info) in &self.global_variables {
            if !info.used {
                // TODO: Report warning for unused global variable
                self.diagnostics.push(Diagnostic::warning(format!(
                    "Global variable '{}' is declared but never used.",
                    name
                )));
            }
        }
    }

    // Collect functions to count number of parameters
    fn collect_functions(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            // If stmt.kind returns a Fun, assign it to fun_stmt
            if let StmtKind::Fun(fun_stmt) = stmt.kind() {
                self.functions
                    .insert(fun_stmt.name.clone(), fun_stmt.params.len());
            }
        }
    }
}

fn contains_break(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt.kind() {
        StmtKind::Break => true,
        StmtKind::If(branch) => {
            contains_break(&branch.then_block)
                || branch.else_block.as_deref().is_some_and(contains_break)
        }
        // A break in a nested loop targets that loop.
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;
    use rstest::rstest;

    #[rstest]
    #[case::no_break("fun main() {\nloop {}\n}", &[2])]
    #[case::direct_break("fun main() { loop { break; } }", &[])]
    #[case::break_in_then("fun main() { loop { if (true) { break; } } }", &[])]
    #[case::break_in_else("fun main() { loop { if (false) {} else { break; } } }", &[])]
    #[case::inner_break("fun main() {\nloop {\nloop { break; }\n}\n}", &[2])]
    #[case::outer_break("fun main() {\nloop {\nloop {}\nbreak;\n}\n}", &[3])]
    fn warns_at_loops_without_a_targeting_break(#[case] source: &str, #[case] lines: &[usize]) {
        let ast = parse(source).unwrap();

        let diagnostics = check(&ast);
        let warning_lines: Vec<_> = diagnostics.iter().map(Located::line).collect();

        assert_eq!(warning_lines, lines);
    }

    #[test]
    fn separate_checks_do_not_share_diagnostics() {
        let first = parse("fun main() { loop {} }").unwrap();
        let second = parse("fun main() {}").unwrap();

        assert_eq!(check(&first).len(), 1);
        assert!(check(&second).is_empty());
    }
}
