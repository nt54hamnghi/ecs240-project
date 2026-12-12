use crate::ast::Ast;
use crate::ast::stmt::{Block, Stmt, StmtKind};
use crate::error::{ErrorGroup, KindContext, Located, LocationContext};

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

    fn check_block(&mut self, ast: &Ast, block: &Block) {
        for stmt in block {
            self.check_stmt(ast, stmt);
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
