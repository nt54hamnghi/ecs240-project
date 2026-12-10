use crate::ast::expr::{Expr, ExprKind};
use crate::ast::stmt::{Stmt, StmtKind};
use std::collections::{HashMap, HashSet};
use std::fmt::Display;

pub struct VariableInfo {
    used: bool,
    is_parameter: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    severity: Severity,
    message: String,
}

impl Diagnostic {
    pub fn warning(message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            message: message.into(),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            message: message.into(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    pub fn is_warning(&self) -> bool {
        self.severity == Severity::Warning
    }
}

impl Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let severity_str = match self.severity {
            Severity::Warning => "Warning",
            Severity::Error => "Error",
        };
        write!(f, "{}: {}", severity_str, self.message)
    }
}

pub struct AstChecker {
    // HashMap to collect function declarations and their number of parameters
    functions: HashMap<String, usize>,

    // Store referenced functions names, this list wont have dupplicates
    used_functions: HashSet<String>,

    // Store global variable declarations and usage
    global_variables: HashMap<String, VariableInfo>,

    // Local variable declarations and usage
    local_variables: HashMap<String, VariableInfo>,

    // Collect warning and errors
    diagnostics: Vec<Diagnostic>,

    // Check if a node is in global or local scope
    in_function: bool,
}

impl AstChecker {
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
            used_functions: HashSet::new(),
            global_variables: HashMap::new(),
            local_variables: HashMap::new(),
            diagnostics: Vec::new(),
            in_function: false,
        }
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt.kind() {
            StmtKind::Loop(loop_stmt) => {
                if !contains_break(&loop_stmt.body) {
                    self.diagnostics.push(Diagnostic::warning(
                        "This loop contains no break statement and may result in an infinite loop.",
                    ));
                }

                for stmt in &loop_stmt.body {
                    self.check_stmt(stmt);
                }
            }

            StmtKind::If(if_stmt) => {
                // Check the condition expression
                self.check_expr(&if_stmt.cond);

                // Check the "then" block
                for stmt in &if_stmt.then_block {
                    self.check_stmt(stmt);
                }

                // Check the "else" block if it exists
                if let Some(block) = &if_stmt.else_block {
                    for stmt in block {
                        self.check_stmt(stmt);
                    }
                }
            }

            StmtKind::Fun(fun_stmt) => {
                self.in_function = true;

                // Check the function parameters
                for param in &fun_stmt.params {
                    self.local_variables.insert(
                        param.clone(),
                        VariableInfo {
                            used: false,
                            is_parameter: true,
                        },
                    );
                }

                // Check the function body
                for stmt in &fun_stmt.body {
                    self.check_stmt(stmt);
                }

                self.check_unused_local_variables();
                self.local_variables.clear();
                self.in_function = false;
            }

            StmtKind::Let(let_stmt) => {
                if let Some(expr) = &let_stmt.init {
                    self.check_expr(expr);
                }

                // Track variable usage
                for name in &let_stmt.names {
                    if self.in_function {
                        self.local_variables.insert(
                            name.clone(),
                            VariableInfo {
                                used: false,
                                is_parameter: false,
                            },
                        );
                    } else {
                        self.global_variables.insert(
                            name.clone(),
                            VariableInfo {
                                used: false,
                                is_parameter: false,
                            },
                        );
                    }
                }
            }

            StmtKind::Assign(assign_stmt) => {
                self.check_expr(&assign_stmt.value);
            }

            StmtKind::Return(return_stmt) => {
                if let Some(expr) = &return_stmt.value {
                    self.check_expr(expr);
                }
            }

            StmtKind::Expr(expr_stmt) => {
                self.check_expr(&expr_stmt.expr);
            }

            _ => {}
        }
    }

    // Check expression
    fn check_expr(&mut self, expr: &Expr) {
        match expr.kind() {
            ExprKind::Integer(_) => {}

            ExprKind::Boolean(_) => {}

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
                if let Some(expected) = self.functions.get(&call_expr.callee) {
                    if *expected != call_expr.args.len() {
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
    for stmt in stmts {
        match stmt.kind() {
            StmtKind::Break => return true,

            StmtKind::If(if_stmt) => {
                // If there is a break statement inside the "If" branch, return true
                if contains_break(&if_stmt.then_block) {
                    return true;
                }

                // If there is an "else" block, check it as well
                if let Some(block) = &if_stmt.else_block {
                    if contains_break(block) {
                        return true;
                    }
                }
            }

            // Do nothing when encountering other statements
            _ => {}
        }
    }

    false
}
