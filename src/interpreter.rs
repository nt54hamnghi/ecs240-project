use std::collections::HashMap;
use std::fmt::{self, Display};
use std::ops::Not;
use std::rc::Rc;

use crate::ast::expr::{CallExpr, Expr, ExprKind, Op};
use crate::ast::stmt::{Block, Stmt, StmtKind};
use crate::ast::{NodeId, SourceLines};
use crate::error::{KindContext, Located, LocationContext};
use crate::parse;
use crate::resolver::{Resolution, resolve};
use crate::value::{self, Value};

pub fn interpret(source: &str) -> color_eyre::Result<()> {
    todo!()
}

#[derive(Debug)]
enum Effect {
    Normal,
    Break,
    Return(Object),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    ValueConversion(#[from] value::Error),
    IntegerOverflow,
    DivisionByZero,
    UninitializedVariable(String),
    ArityMismatch { expected: usize, actual: usize },
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::ValueConversion(error) => error.kind(),
            Self::IntegerOverflow => "IntegerOverflow",
            Self::DivisionByZero => "DivisionByZero",
            Self::UninitializedVariable(_) => "UninitializedVariable",
            Self::ArityMismatch { .. } => "ArityMismatch",
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValueConversion(error) => Display::fmt(error, f),
            Self::IntegerOverflow => f.write_str("result is outside the i64 range"),
            Self::DivisionByZero => f.write_str("cannot divide by zero"),
            Self::UninitializedVariable(name) => {
                write!(f, "'{name}' was read before it had a value")
            }
            Self::ArityMismatch { expected, actual } => {
                write!(f, "expected {expected} argument(s), got {actual}")
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Object {
    Value(Option<Value>),
    Fun(Rc<Stmt>),
    Builtin,
}

impl Object {
    fn unwrap_value(self) -> Value {
        let Self::Value(Some(value)) = self else {
            panic!()
        };
        value
    }

    fn unwrap_fun(self) -> Rc<Stmt> {
        let Self::Fun(fun) = self else { panic!() };
        fun
    }
}

impl From<Value> for Object {
    fn from(value: Value) -> Self {
        Self::Value(Some(value))
    }
}

impl From<i64> for Object {
    fn from(value: i64) -> Self {
        Value::from(value).into()
    }
}

impl From<bool> for Object {
    fn from(value: bool) -> Self {
        Value::from(value).into()
    }
}

#[derive(Debug)]
#[cfg_attr(test, derive(Default))]
struct Interpreter {
    globals: HashMap<String, Object>,
    locals: Vec<HashMap<String, Object>>,
    resolution: Resolution,
    lines: SourceLines,
}

impl Interpreter {
    fn new(resolution: Resolution, lines: SourceLines) -> Self {
        Self {
            globals: HashMap::from([
                ("print".into(), Object::Builtin),
                ("println".into(), Object::Builtin),
            ]),
            locals: Vec::new(),
            resolution,
            lines,
        }
    }

    pub fn interpret(source: &str) -> color_eyre::Result<()> {
        let ast = parse(source)?;
        let resolution = resolve(&ast)?;
        let (stmts, lines) = ast.into_parts();

        let mut interpreter = Interpreter::new(resolution, lines);

        // Functions are visible throughout the program. Register them before
        // executing so a call can find its function even when the declaration
        // appears later in the source.
        for stmt in &stmts {
            if let StmtKind::Fun(fun_stmt) = stmt.kind() {
                let fun = Object::Fun(Rc::clone(stmt));
                interpreter.globals.insert(fun_stmt.name.clone(), fun);
            }
        }

        for stmt in stmts {
            let effect = interpreter.exec(&stmt)?;
            assert!(matches!(effect, Effect::Normal));
        }
        Ok(())
    }

    fn exec(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        match stmt.kind() {
            StmtKind::Let(_) => self.exec_let_stmt(stmt),
            StmtKind::Assign(_) => self.exec_assign_stmt(stmt),
            StmtKind::If(_) => self.exec_if_stmt(stmt),
            StmtKind::Loop(_) => self.exec_loop_stmt(stmt),
            StmtKind::Break => self.exec_break_stmt(stmt),
            StmtKind::Return(_) => self.exec_return_stmt(stmt),
            StmtKind::Expr(_) => self.exec_expr_stmt(stmt),
            // Function declarations are registered upfront before execution.
            StmtKind::Fun(_) => Ok(Effect::Normal),
        }
    }

    fn exec_stmts(&mut self, stmts: &[Stmt]) -> Result<Effect, Located<Error>> {
        for stmt in stmts {
            let flow = self.exec(stmt)?;
            if !matches!(flow, Effect::Normal) {
                return Ok(flow);
            }
        }
        Ok(Effect::Normal)
    }

    fn exec_block(&mut self, block: &Block) -> Result<Effect, Located<Error>> {
        self.enter();
        let result = self.exec_stmts(block);
        self.exit();
        result
    }

    fn exec_let_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (_, let_stmt) = stmt.unwrap_let();
        let init = let_stmt
            .init
            .as_ref()
            .map(|expr| self.eval(expr))
            .transpose()?;

        let scope = self.current_scope_mut();

        if let Some(object) = init {
            let name = let_stmt.names.last().unwrap().clone();
            scope.insert(name, object);
        } else {
            // After `let x = 1; let x;`, reading `x` should report that it is
            // uninitialized. Removing the old entry makes that happen.
            for name in &let_stmt.names {
                scope.remove(name);
            }
        }
        Ok(Effect::Normal)
    }

    fn exec_assign_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (id, stmt) = stmt.unwrap_assign();
        let object = self.eval(&stmt.value)?;
        self.scope_mut(id).insert(stmt.name.clone(), object);
        Ok(Effect::Normal)
    }

    fn exec_if_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (_id, _stmt) = stmt.unwrap_if();
        todo!()
    }

    fn exec_loop_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (_id, _stmt) = stmt.unwrap_loop();
        todo!()
    }

    fn exec_break_stmt(&mut self, _stmt: &Stmt) -> Result<Effect, Located<Error>> {
        todo!()
    }

    fn exec_return_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (_, stmt) = stmt.unwrap_return();
        let value = match &stmt.value {
            Some(expr) => self.eval(expr)?,
            None => Object::Value(None),
        };
        Ok(Effect::Return(value))
    }

    fn exec_expr_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (_, stmt) = stmt.unwrap_expr();
        self.eval(&stmt.expr)?;
        Ok(Effect::Normal)
    }

    fn eval(&mut self, expr: &Expr) -> Result<Object, Located<Error>> {
        match expr.kind() {
            ExprKind::Integer(n) => Ok((*n).into()),
            ExprKind::Boolean(b) => Ok((*b).into()),
            ExprKind::Ident(_) => self.eval_ident(expr),
            ExprKind::Unary(_) => self.eval_unary_expr(expr),
            ExprKind::Binary(_) => self.eval_binary_expr(expr),
            ExprKind::Call(_) => self.eval_call_expr(expr),
        }
    }

    fn eval_ident(&mut self, expr: &Expr) -> Result<Object, Located<Error>> {
        self.get_var(expr)
    }

    fn get_var(&self, expr: &Expr) -> Result<Object, Located<Error>> {
        let (id, ident) = expr.unwrap_ident();
        let line = self.line(id);
        self.scope(id)
            .get(ident)
            .cloned()
            .ok_or_else(|| Error::UninitializedVariable(ident.to_owned()).on(line))
    }

    fn eval_call_expr(&mut self, expr: &Expr) -> Result<Object, Located<Error>> {
        let (id, call) = expr.unwrap_call();
        let line = self.line(id);

        let Some(obj) = self.globals.get(&call.callee).cloned() else {
            todo!()
        };

        match obj {
            Object::Fun(stmt) => {
                let (_, fun) = stmt.unwrap_fun();
                check_arity(&fun.params, &call.args).map_err(|err| err.on(line))?;
                let args = self.eval_call_args(&call.args)?;
                self.enter();
                let pairs = fun.params.iter().cloned().zip(args);
                self.current_scope_mut().extend(pairs);
                let result = self.exec_stmts(&fun.body);
                self.exit();

                match result? {
                    Effect::Normal => Ok(Object::Value(None)),
                    Effect::Return(value) => Ok(value),
                    Effect::Break => unreachable!("break escaped a function body"),
                }
            }
            Object::Builtin => todo!(),
            _ => todo!(),
        }
    }

    fn eval_call_args(&mut self, args: &[Expr]) -> Result<Vec<Object>, Located<Error>> {
        let args = args
            .iter()
            .map(|arg| self.eval(arg))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(args)
    }

    fn eval_unary_expr(&mut self, expr: &Expr) -> Result<Object, Located<Error>> {
        let (id, expr) = expr.unwrap_unary();
        let operand = self.eval(&expr.operand)?;

        let line = self.line(id);
        let operand = operand.unwrap_value();
        Self::apply_unary(expr.op, operand)
            .map(From::from)
            .map_err(|err| err.on(line))
    }

    fn apply_unary(op: Op, operand: Value) -> Result<Value, Error> {
        let value = match op {
            Op::Neg => i64::try_from(operand)?
                .checked_neg()
                .ok_or(Error::IntegerOverflow)?
                .into(),
            Op::Not => bool::try_from(operand)?.not().into(),
            op => unreachable!("invalid unary operator {op:?}"),
        };
        Ok(value)
    }

    fn eval_binary_expr(&mut self, expr: &Expr) -> Result<Object, Located<Error>> {
        let (id, expr) = expr.unwrap_binary();
        let left = self.eval(&expr.left)?;
        let right = self.eval(&expr.right)?;

        let line = self.line(id);
        let left = left.unwrap_value();
        let right = right.unwrap_value();
        Self::apply_binary(expr.op, left, right)
            .map(From::from)
            .map_err(|err| err.on(line))
    }

    fn apply_binary(op: Op, left: Value, right: Value) -> Result<Value, Error> {
        macro_rules! int_op {
            ($left:ident + $right:ident) => {
                int_op!(@checked $left, $right, checked_add)
            };
            ($left:ident - $right:ident) => {
                int_op!(@checked $left, $right, checked_sub)
            };
            ($left:ident * $right:ident) => {
                int_op!(@checked $left, $right, checked_mul)
            };
            ($left:ident / $right:ident) => {{
                let left = i64::try_from($left)?;
                let right = i64::try_from($right)?;
                if right == 0 {
                    return Err(Error::DivisionByZero);
                }

                left.checked_div(right).ok_or(Error::IntegerOverflow)?.into()
            }};
            ($left:ident $operator:tt $right:ident) => {{
                let left = i64::try_from($left)?;
                let right = i64::try_from($right)?;

                (left $operator right).into()
            }};
            (@checked $left:ident, $right:ident, $method:ident) => {{
                let left = i64::try_from($left)?;
                let right = i64::try_from($right)?;

                left.$method(right)
                    .ok_or(Error::IntegerOverflow)?
                    .into()
            }};
        }

        macro_rules! bool_op {
            ($left:ident $operator:tt $right:ident) => {{
                let left = bool::try_from($left)?;
                let right = bool::try_from($right)?;

                (left $operator right).into()
            }};
        }

        let result = match op {
            Op::Add => int_op!(left + right),
            Op::Sub => int_op!(left - right),
            Op::Mul => int_op!(left * right),
            Op::Div => int_op!(left / right),
            Op::Eq => int_op!(left == right),
            Op::Ne => int_op!(left != right),
            Op::Gt => int_op!(left > right),
            Op::Ge => int_op!(left >= right),
            Op::Lt => int_op!(left < right),
            Op::Le => int_op!(left <= right),
            Op::And => bool_op!(left && right),
            Op::Or => bool_op!(left || right),
            op => unreachable!("invalid binary operator {op:?}"),
        };

        Ok(result)
    }

    /// Returns the source line associated with the given node ID.
    fn line(&self, id: NodeId) -> usize {
        self.lines.get(&id).copied().unwrap()
    }

    /// Returns the scope for the variable use at `id`.
    ///
    /// Uses the resolved lexical distance to find the local scope.
    /// If `id` has no local resolution, returns the global scope.
    ///
    /// # Panics
    ///
    /// Panics if the resolved distance falls outside the active local scopes.
    fn scope(&self, id: NodeId) -> &HashMap<String, Object> {
        match self.resolution.get(&id) {
            Some(d) => {
                let idx = self.locals.len() - 1 - d;
                &self.locals[idx]
            }
            None => &self.globals,
        }
    }

    /// Returns the mutable scope for the variable use at `id`.
    ///
    /// Uses the resolved lexical distance to find the local scope.
    /// If `id` has no local resolution, returns the global scope.
    ///
    /// # Panics
    ///
    /// Panics if the resolved distance falls outside the active local scopes.
    fn scope_mut(&mut self, id: NodeId) -> &mut HashMap<String, Object> {
        match self.resolution.get(&id) {
            Some(d) => {
                let idx = self.locals.len() - 1 - d;
                &mut self.locals[idx]
            }
            None => &mut self.globals,
        }
    }

    /// Returns the innermost local scope, or the global scope at the top level.
    fn current_scope_mut(&mut self) -> &mut HashMap<String, Object> {
        self.locals.last_mut().unwrap_or(&mut self.globals)
    }

    /// Pushes a new empty local scope.
    fn enter(&mut self) {
        self.locals.push(HashMap::new());
    }

    /// Removes the innermost local scope.
    ///
    /// # Panics
    ///
    /// Panics if there is no active local scope.
    fn exit(&mut self) {
        self.locals.pop().expect("no active local scope");
    }
}

fn check_arity(params: &[String], args: &[Expr]) -> Result<(), Error> {
    let expected = params.len();
    let actual = args.len();
    if actual != expected {
        return Err(Error::ArityMismatch { expected, actual });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    mod scope {
        use super::super::*;
        use rstest::rstest;
        use std::ptr;

        #[test]
        fn uses_global_scope_without_local_resolution() {
            let id = Expr::new_ident("x").id();
            let mut interpreter = Interpreter::default();
            interpreter.enter();

            let scope = interpreter.scope(id);

            assert!(ptr::eq(scope, &interpreter.globals));
        }

        #[test]
        fn uses_innermost_scope_at_distance_zero() {
            let id = Expr::new_ident("x").id();
            let mut interpreter = Interpreter::default();
            interpreter.enter();
            interpreter.enter();
            interpreter.resolution.insert(id, 0);

            let scope = interpreter.scope(id);

            assert!(ptr::eq(scope, &interpreter.locals[1]));
        }

        #[rstest]
        #[case::parent(1, 1)]
        #[case::outermost(2, 0)]
        fn uses_outer_scope_at_resolved_distance(#[case] distance: usize, #[case] index: usize) {
            let id = Expr::new_ident("x").id();
            let mut interpreter = Interpreter::default();
            interpreter.enter();
            interpreter.enter();
            interpreter.enter();
            interpreter.resolution.insert(id, distance);

            let scope = interpreter.scope(id);

            assert!(ptr::eq(scope, &interpreter.locals[index]));
        }
    }

    mod exec {
        use super::super::*;

        #[test]
        fn reports_expression_statement_error() {
            let expr = Expr::new_binary(42.into(), Op::Div, 0.into());
            let mut interpreter = Interpreter::default();
            interpreter.lines.insert(expr.id(), 1);
            let stmt = Stmt::new_expr(expr);

            let error = interpreter.exec(&stmt).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 1] DivisionByZero: cannot divide by zero"
            );
        }
    }

    mod eval {
        use super::super::*;
        use rstest::rstest;

        fn eval_expr(expr: &Expr) -> Result<Object, Located<Error>> {
            let mut interpreter = Interpreter::default();
            interpreter.lines.insert(expr.id(), 1);
            interpreter.eval(expr)
        }

        #[test]
        fn reports_uninitialized_variable() {
            let expr = Expr::new_ident("x");
            let error = eval_expr(&expr).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 1] UninitializedVariable: 'x' was read before it had a value"
            );
        }

        #[rstest]
        #[case::neg_positive(Op::Neg, Expr::new_integer(42), Value::Integer(-42))]
        #[case::neg_negative(Op::Neg, Expr::new_integer(-42), Value::Integer(42))]
        #[case::neg_zero(Op::Neg, Expr::new_integer(0), Value::Integer(0))]
        #[case::not_true(Op::Not, Expr::new_bool(true), Value::Boolean(false))]
        #[case::not_false(Op::Not, Expr::new_bool(false), Value::Boolean(true))]
        fn evaluates_unary_expr(#[case] op: Op, #[case] operand: Expr, #[case] expected: Value) {
            let expr = Expr::new_unary(op, operand);
            let value = eval_expr(&expr).unwrap().unwrap_value();

            assert_eq!(value, expected);
        }

        #[rstest]
        #[case::neg_boolean(
            Op::Neg,
            Expr::new_bool(true),
            "[line 1] ValueConversionError: unable to convert true to integer"
        )]
        #[case::not_integer(
            Op::Not,
            Expr::new_integer(42),
            "[line 1] ValueConversionError: unable to convert 42 to boolean"
        )]
        fn reports_invalid_unary_expr(
            #[case] op: Op,
            #[case] operand: Expr,
            #[case] expected: &str,
        ) {
            let expr = Expr::new_unary(op, operand);

            let error = eval_expr(&expr).unwrap_err();
            assert_eq!(error.to_string(), expected);
        }

        #[test]
        fn reports_negation_overflow() {
            let expr = Expr::new_unary(Op::Neg, Expr::new_integer(i64::MIN));

            let error = eval_expr(&expr).unwrap_err();
            assert!(matches!(error.into_inner(), Error::IntegerOverflow));
        }

        #[rstest]
        #[case::add(Op::Add, 7, 3, 10)]
        #[case::sub(Op::Sub, 7, 3, 4)]
        #[case::mul(Op::Mul, -7, 3, -21)]
        #[case::div(Op::Div, -7, 3, -2)]
        fn evaluates_integer_arithmetic(
            #[case] op: Op,
            #[case] left: i64,
            #[case] right: i64,
            #[case] expected: i64,
        ) {
            let expr = Expr::new_binary(left.into(), op, right.into());
            let value = eval_expr(&expr).unwrap().unwrap_value();

            assert_eq!(value, Value::Integer(expected));
        }

        #[rstest]
        #[case::eq_true(Op::Eq, 3, 3, true)]
        #[case::eq_false(Op::Eq, 7, 3, false)]
        #[case::ne_true(Op::Ne, 7, 3, true)]
        #[case::ne_false(Op::Ne, 3, 3, false)]
        #[case::gt_true(Op::Gt, 7, 3, true)]
        #[case::gt_false(Op::Gt, 3, 3, false)]
        #[case::ge_true(Op::Ge, 3, 3, true)]
        #[case::ge_false(Op::Ge, 3, 7, false)]
        #[case::lt_true(Op::Lt, 3, 7, true)]
        #[case::lt_false(Op::Lt, 3, 3, false)]
        #[case::le_true(Op::Le, 3, 3, true)]
        #[case::le_false(Op::Le, 7, 3, false)]
        fn evaluates_integer_comparison(
            #[case] op: Op,
            #[case] left: i64,
            #[case] right: i64,
            #[case] expected: bool,
        ) {
            let expr = Expr::new_binary(left.into(), op, right.into());
            let value = eval_expr(&expr).unwrap().unwrap_value();

            assert_eq!(value, Value::Boolean(expected));
        }

        #[rstest]
        #[case::and_true_true(Op::And, true, true, true)]
        #[case::and_true_false(Op::And, true, false, false)]
        #[case::and_false_true(Op::And, false, true, false)]
        #[case::and_false_false(Op::And, false, false, false)]
        #[case::or_true_true(Op::Or, true, true, true)]
        #[case::or_true_false(Op::Or, true, false, true)]
        #[case::or_false_true(Op::Or, false, true, true)]
        #[case::or_false_false(Op::Or, false, false, false)]
        fn evaluates_boolean_binary_expr(
            #[case] op: Op,
            #[case] left: bool,
            #[case] right: bool,
            #[case] expected: bool,
        ) {
            let expr = Expr::new_binary(left.into(), op, right.into());
            let value = eval_expr(&expr).unwrap().unwrap_value();

            assert_eq!(value, Value::Boolean(expected));
        }

        #[rstest]
        #[case::arithmetic_left(Expr::new_bool(true), Op::Add, Expr::new_integer(1))]
        #[case::arithmetic_right(Expr::new_integer(1), Op::Add, Expr::new_bool(true))]
        #[case::comparison(Expr::new_bool(true), Op::Eq, Expr::new_bool(true))]
        #[case::boolean_left(Expr::new_integer(1), Op::And, Expr::new_bool(true))]
        #[case::boolean_right(Expr::new_bool(true), Op::Or, Expr::new_integer(1))]
        fn rejects_invalid_binary_operands(
            #[case] left: Expr,
            #[case] op: Op,
            #[case] right: Expr,
        ) {
            let expr = Expr::new_binary(left, op, right);

            let error = eval_expr(&expr).unwrap_err();
            assert!(matches!(error.into_inner(), Error::ValueConversion(_)));
        }

        #[rstest]
        #[case::add(Op::Add, i64::MAX, 1)]
        #[case::sub(Op::Sub, i64::MIN, 1)]
        #[case::mul(Op::Mul, i64::MAX, 2)]
        #[case::div(Op::Div, i64::MIN, -1)]
        fn reports_binary_overflow(#[case] op: Op, #[case] left: i64, #[case] right: i64) {
            let expr = Expr::new_binary(left.into(), op, right.into());

            let error = eval_expr(&expr).unwrap_err();
            assert!(matches!(error.into_inner(), Error::IntegerOverflow));
        }

        #[test]
        fn reports_division_by_zero() {
            let expr = Expr::new_binary(Expr::new_integer(42), Op::Div, Expr::new_integer(0));

            let error = eval_expr(&expr).unwrap_err();
            assert_eq!(
                error.to_string(),
                "[line 1] DivisionByZero: cannot divide by zero"
            );
            assert!(matches!(error.into_inner(), Error::DivisionByZero));
        }
    }
}
