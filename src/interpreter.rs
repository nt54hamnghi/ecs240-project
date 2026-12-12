use std::collections::HashMap;
use std::ops::Not;
use std::rc::Rc;

use crate::ast::expr::{Expr, ExprKind, Op};
use crate::ast::stmt::{Block, FunStmt, Stmt, StmtKind};
use crate::ast::{NodeId, SourceLines};
use crate::error::{KindContext, Located, LocationContext};
use crate::object::{BUILTIN_FUN_NAMES, Object};
use crate::parse;
use crate::resolver::{Resolution, resolve};
use crate::value::{self, Value};

pub fn interpret(source: &str) -> color_eyre::Result<()> {
    Interpreter::interpret(source)
}

#[derive(Debug)]
enum Effect {
    Normal,
    Break,
    Return(Object),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("expected {expected} argument(s), got {actual}")]
    ArityMismatch { expected: usize, actual: usize },
    #[error("cannot divide by zero")]
    DivisionByZero,
    #[error("'if' condition must be a boolean")]
    ExpectedCondition,
    #[error("expected a value, found {0}")]
    ExpectedValue(String),
    #[error("result is outside the i64 range")]
    IntegerOverflow,
    #[error("expected '{0}' to be a function")]
    NotCallable(String),
    #[error("unknown name '{0}'")]
    UndefinedFun(String),
    #[error("'{0}' was read before it had a value")]
    UninitializedVariable(String),
    #[error(transparent)]
    ValueConversion(#[from] value::Error),
    #[error("repetition count cannot be negative: {0}")]
    NegativeRepeatCount(i64),
    #[error("repetition count exceeds maximum of 1000000: {0}")]
    RepeatCountTooLarge(i64),
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::ArityMismatch { .. } => "ArityMismatch",
            Self::DivisionByZero => "DivisionByZero",
            Self::ExpectedCondition => "ExpectedCondition",
            Self::ExpectedValue(_) => "ExpectedValue",
            Self::IntegerOverflow => "IntegerOverflow",
            Self::NotCallable(_) => "NotCallable",
            Self::UndefinedFun(_) => "UndefinedFunction",
            Self::UninitializedVariable(_) => "UninitializedVariable",
            Self::NegativeRepeatCount(_) => "NegativeRepeatCount",
            Self::RepeatCountTooLarge(_) => "RepeatCountTooLarge",
            Self::ValueConversion(error) => error.kind(),
        }
    }
}

impl Object {
    pub fn into_value(self) -> Result<Value, Error> {
        match self {
            Self::Value(Some(value)) => Ok(value),
            object => Err(Error::ExpectedValue(object.to_string())),
        }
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
            globals: BUILTIN_FUN_NAMES
                .into_iter()
                .map(|name| (name.into(), Object::BuiltinFun(name)))
                .collect(),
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
                let fun = Object::UserFun(Rc::clone(stmt));
                interpreter.globals.insert(fun_stmt.name.clone(), fun);
            }
        }

        for stmt in stmts {
            let effect = interpreter.exec(&stmt)?;
            assert!(matches!(effect, Effect::Normal));
        }

        let fun = interpreter
            .globals
            .get("main")
            .cloned()
            .unwrap()
            .unwrap_user_fun();
        let (_, main) = fun.unwrap_fun();
        interpreter.call_user_fun(main, Vec::new())?;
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
        let (_, stmt) = stmt.unwrap_if();
        let cond = self.eval(&stmt.cond)?;
        let Object::Value(Some(Value::Boolean(cond))) = cond else {
            let line = self.line(stmt.cond.id());
            return Err(Error::ExpectedCondition.on(line));
        };

        if cond {
            self.exec_block(&stmt.then_block)
        } else if let Some(block) = &stmt.else_block {
            self.exec_block(block)
        } else {
            Ok(Effect::Normal)
        }
    }

    fn exec_loop_stmt(&mut self, stmt: &Stmt) -> Result<Effect, Located<Error>> {
        let (_, stmt) = stmt.unwrap_loop();
        loop {
            match self.exec_block(&stmt.body)? {
                Effect::Normal => {}
                Effect::Break => return Ok(Effect::Normal),
                effect @ Effect::Return(_) => return Ok(effect),
            }
        }
    }

    fn exec_break_stmt(&mut self, _stmt: &Stmt) -> Result<Effect, Located<Error>> {
        Ok(Effect::Break)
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
            ExprKind::Character(c) => Ok((*c).into()),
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
            return Err(Error::UndefinedFun(call.callee.clone()).on(line));
        };

        match obj {
            Object::UserFun(stmt) => {
                let (_, fun) = stmt.unwrap_fun();
                check_arity(&fun.params, &call.args).map_err(|err| err.on(line))?;
                let args = self.eval_call_args(&call.args)?;
                self.call_user_fun(fun, args)
            }
            Object::BuiltinFun(name) => match name {
                "print" => {
                    let args = self.eval_call_args(&call.args)?;
                    print(&args)
                }
                "println" => {
                    let args = self.eval_call_args(&call.args)?;
                    println(&args)
                }
                "print_ascii" | "println_ascii" => {
                    let args = self.eval_call_args(&call.args)?;
                    let output =
                        ascii_output(args, name == "println_ascii").map_err(|err| err.on(line))?;
                    print!("{output}");
                    Ok(Object::Value(None))
                }

                "repeat" => {
                    let args = self.eval_call_args(&call.args)?;
                    let output = repeat_output(args).map_err(|err| err.on(line))?;

                    print!("{output}");
                    Ok(Object::Value(None))
                }

                _ => unreachable!("unregistered builtin {name}"),
            },
            Object::Value(_) => Err(Error::NotCallable(call.callee.clone()).on(line)),
        }
    }

    fn call_user_fun(
        &mut self,
        fun: &FunStmt,
        args: Vec<Object>,
    ) -> Result<Object, Located<Error>> {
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
        let operand = operand.into_value().map_err(|err| err.on(line))?;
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
        let left = left.into_value().map_err(|err| err.on(line))?;
        let right = right.into_value().map_err(|err| err.on(line))?;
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
            Op::Eq => match (left, right) {
                (Value::Character(a), Value::Character(b)) => (a == b).into(),
                _ => int_op!(left == right),
            },
            Op::Ne => match (left, right) {
                (Value::Character(a), Value::Character(b)) => (a != b).into(),
                _ => int_op!(left != right),
            },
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

fn println(args: &[Object]) -> Result<Object, Located<Error>> {
    let result = print(args)?;
    println!();
    Ok(result)
}

fn print(args: &[Object]) -> Result<Object, Located<Error>> {
    let output = args
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    print!("{output}");
    Ok(Object::Value(None))
}

fn ascii_output(args: Vec<Object>, newline: bool) -> Result<String, Error> {
    let mut output = String::new();
    for arg in args {
        let number = i64::try_from(arg.into_value()?)?;
        let c = char::from(number.rem_euclid(128) as u8);
        output.push(c);
    }
    if newline {
        output.push('\n');
    }
    Ok(output)
}

fn repeat_output(args: Vec<Object>) -> Result<String, Error> {
    if args.len() != 2 {
        return Err(Error::ArityMismatch {
            expected: 2,
            actual: args.len(),
        });
    }
    let mut args = args.into_iter();

    let character = char::try_from(args.next().unwrap().into_value()?)?;

    let count = i64::try_from(args.next().unwrap().into_value()?)?;

    if count < 0 {
        return Err(Error::NegativeRepeatCount(count));
    }

    if count > 1_000_000 {
        return Err(Error::RepeatCountTooLarge(count));
    }

    Ok(character.to_string().repeat(count as usize))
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
    mod ascii {
        use super::super::*;
        use rstest::rstest;

        #[rstest]
        #[case::empty(&[], false, "")]
        #[case::joined(&[72, 105], false, "Hi")]
        #[case::hello_world(
            &[72, 101, 108, 108, 111, 44, 32, 119, 111, 114, 108, 100, 33],
            false,
            "Hello, world!"
        )]
        #[case::wrapped(&[200, -23], false, "Hi")]
        #[case::newline(&[72, 105], true, "Hi\n")]
        #[case::empty_newline(&[], true, "\n")]
        fn formats_ascii_output(
            #[case] numbers: &[i64],
            #[case] newline: bool,
            #[case] expected: &str,
        ) {
            let args = numbers.iter().copied().map(Object::from).collect();
            let output = ascii_output(args, newline).unwrap();

            assert_eq!(output, expected);
        }

        #[rstest]
        #[case::stars('*', 5, "*****")]
        #[case::spaces(' ', 3, "   ")]
        #[case::single('#', 1, "#")]
        #[case::zero('*', 0, "")]
        fn formats_repeat_output(
            #[case] character: char,
            #[case] count: i64,
            #[case] expected: &str,
        ) {
            let args = vec![Object::from(character), Object::from(count)];

            let output = repeat_output(args).unwrap();

            assert_eq!(output, expected);
        }

        #[rstest]
        #[case::negative_one(-1)]
        #[case::negative_five(-5)]
        #[case::minimum(i64::MIN)]
        fn rejects_negative_repeat_count(#[case] count: i64) {
            let args = vec![Object::from('*'), Object::from(count)];

            let error = repeat_output(args).unwrap_err();

            assert!(matches!(
                error,
                Error::NegativeRepeatCount(n) if n == count
            ));
        }

        #[rstest]
        #[case::above_limit(1_000_001)]
        #[case::large(10_000_000)]
        #[case::maximum(i64::MAX)]
        fn rejects_excessive_repeat_count(#[case] count: i64) {
            let args = vec![Object::from('*'), Object::from(count)];

            let error = repeat_output(args).unwrap_err();

            // TODO: Verify the error
            assert!(matches!(
                error,
                Error::RepeatCountTooLarge(n) if n == count
            ));
        }

        #[rstest]
        #[case::empty(vec![])]
        #[case::missing_count(vec![
            Object::from('*')
        ])]
        #[case::extra_argument(vec![
            Object::from('*'),
            Object::from(5_i64),
            Object::from(10_i64)
        ])]
        fn rejects_invalid_repeat_arity(#[case] args: Vec<Object>) {
            let actual_count = args.len();

            let error = repeat_output(args).unwrap_err();

            assert!(matches!(
                error,
                Error::ArityMismatch { expected: 2, actual } if actual == actual_count
            ));
        }

        #[rstest]
        #[case::integer_character(42_i64.into(), 5_i64.into())]
        #[case::boolean_character(true.into(), 5_i64.into())]
        #[case::boolean_count('*'.into(), false.into())]
        #[case::character_count('*'.into(), '#'.into())]
        fn rejects_invalid_repeat_types(#[case] character: Object, #[case] count: Object) {
            let args = vec![character, count];

            let error = repeat_output(args).unwrap_err();

            // TODO: Verify the error
            assert!(matches!(error, Error::ValueConversion(_)));
        }
    }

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
        use rstest::rstest;

        #[test]
        fn interpret_runs_main_after_initializing_globals() {
            let error = Interpreter::interpret("let divisor = 0;\nfun main() { 1 / divisor; }")
                .unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 2] DivisionByZero: cannot divide by zero"
            );
        }

        #[test]
        fn let_stmt_binds_initializer_in_current_scope() {
            let mut runner = Interpreter::default();

            runner.enter();
            let stmt = Stmt::new_let(vec!["x".into()], Some(42.into()));
            runner.exec(&stmt).unwrap();

            assert!(matches!(
                runner.locals[0].get("x"),
                Some(Object::Value(Some(Value::Integer(42))))
            ));
        }

        #[test]
        fn let_stmt_without_initializer_clears_previous_binding() {
            let mut runner = Interpreter::default();

            runner.globals.insert("x".into(), 42.into());
            let stmt = Stmt::new_let(vec!["x".into()], None);
            runner.exec(&stmt).unwrap();

            let expr = Expr::new_ident("x");
            runner.lines.insert(expr.id(), 1);
            let error = runner.eval(&expr).unwrap_err();

            assert!(matches!(
                error.into_inner(),
                Error::UninitializedVariable(name) if name == "x"
            ));
        }

        #[test]
        fn assign_stmt_updates_resolved_enclosing_binding() {
            let mut runner = Interpreter::default();

            runner.enter();
            runner.current_scope_mut().insert("x".into(), 0.into());
            runner.enter();
            let stmt = Stmt::new_assign("x".into(), 42.into());
            runner.resolution.insert(stmt.id(), 1);

            runner.exec(&stmt).unwrap();

            assert!(matches!(
                runner.locals[0].get("x"),
                Some(Object::Value(Some(Value::Integer(42))))
            ));
        }

        #[test]
        fn expr_stmt_returns_normal_on_success() {
            let mut runner = Interpreter::default();
            let stmt = Stmt::new_expr(42.into());

            let effect = runner.exec(&stmt).unwrap();

            assert!(matches!(effect, Effect::Normal));
        }

        #[test]
        fn reports_expression_statement_error() {
            let mut runner = Interpreter::default();

            let expr = Expr::new_binary(42.into(), Op::Div, 0.into());
            runner.lines.insert(expr.id(), 1);
            let stmt = Stmt::new_expr(expr);
            let error = runner.exec(&stmt).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 1] DivisionByZero: cannot divide by zero"
            );
        }

        // Division by zero fails the test if a skipped branch runs or if a
        // return inside the selected branch fails to exit main.
        #[rstest]
        #[case::then_branch("if (true) { return; } else { 1 / 0; } 1 / 0;")]
        #[case::else_branch("if (false) { 1 / 0; } else { return; } 1 / 0;")]
        #[case::no_else_branch("if (false) { 1 / 0; }")]
        fn if_stmt_exec_only_the_selected_branch(#[case] body: &str) {
            let source = format!("fun main() {{ {body} }}");
            Interpreter::interpret(&source).unwrap();
        }

        #[rstest]
        #[case::integer("1")]
        #[case::empty_result("empty()")]
        fn if_stmt_rejects_a_non_boolean_condition(#[case] cond: &str) {
            let source = format!("fun empty() {{}}\nfun main() {{ if ({cond}) {{}} }}");
            let error = Interpreter::interpret(&source).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 2] ExpectedCondition: 'if' condition must be a boolean"
            );
        }

        #[test]
        fn loop_stmt_repeats_until_break() {
            // The check after the loop divides by zero unless break exits
            // the loop after exactly two iterations.
            Interpreter::interpret(
                "fun main() {
                    let count = 0;
                    loop {
                        count = count + 1;
                        if (count >= 2) { break; }
                    }
                    if (count != 2) { 1 / 0; }
                }",
            )
            .unwrap();
        }

        #[test]
        fn break_stmt_exits_only_the_innermost_loop() {
            let error = Interpreter::interpret(
                "fun main() {
                    loop {
                        loop { break; 1 / 0; }
                        1 / 0;
                    }
                }",
            )
            .unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 4] DivisionByZero: cannot divide by zero"
            );
        }

        #[test]
        fn loop_stmt_propagates_return() {
            Interpreter::interpret("fun main() { loop { return; } 1 / 0; }").unwrap();
        }
    }

    mod call {
        use super::super::*;
        use rstest::rstest;

        fn prepare_call(source: &str) -> (Interpreter, Expr) {
            let ast = parse(&format!("fun main() {{}}\n{source}")).unwrap();
            let resolution = resolve(&ast).unwrap();
            let (stmts, lines) = ast.into_parts();
            let mut interpreter = Interpreter::new(resolution, lines);

            let (binding, functions) = stmts.split_last().unwrap();
            for stmt in functions {
                let (_, fun) = stmt.unwrap_fun();
                interpreter
                    .globals
                    .insert(fun.name.clone(), Object::UserFun(Rc::clone(stmt)));
            }

            let (_, binding) = binding.unwrap_let();
            (interpreter, binding.init.clone().unwrap())
        }

        #[test]
        fn evaluates_arguments_in_the_caller_scope() {
            let (mut interpreter, call) = prepare_call(
                "fun subtract(a, b) { return a - b; }
                 fun caller(x) { return subtract(x, 2); }
                 let result = caller(44);",
            );

            let value = interpreter.eval(&call).unwrap().unwrap_value();

            assert_eq!(value, Value::Integer(42));
        }

        #[test]
        fn skips_statements_after_return() {
            let (mut interpreter, call) =
                prepare_call("fun f() { return 42; 1 / 0; } let result = f();");

            let value = interpreter.eval(&call).unwrap().unwrap_value();

            assert_eq!(value, Value::Integer(42));
        }

        #[rstest]
        #[case::bare_return("fun f() { return; } let result = f();")]
        #[case::fallthrough("fun f() {} let result = f();")]
        fn returns_empty_value(#[case] source: &str) {
            let (mut interpreter, call) = prepare_call(source);

            let value = interpreter.eval(&call).unwrap();

            assert!(matches!(value, Object::Value(None)));
        }

        #[test]
        fn checks_arity_before_evaluating_arguments() {
            let (mut interpreter, call) = prepare_call(
                "fun f() {}
                 let result = f(1 / 0);",
            );

            let error = interpreter.eval(&call).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 3] ArityMismatch: expected 0 argument(s), got 1"
            );
        }

        #[test]
        fn reports_call_to_a_global_replaced_by_a_value() {
            let error = Interpreter::interpret(
                "fun f() { return 1; }
                 fun helper() { return f(); }
                 let f = 42;
                 fun main() { helper(); }",
            )
            .unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 2] NotCallable: expected 'f' to be a function"
            );
        }

        #[test]
        fn reports_errors_at_the_return_expression() {
            let (mut interpreter, call) = prepare_call(
                "fun f() { return 1 / 0; }
                 let result = f();",
            );

            let error = interpreter.eval(&call).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 2] DivisionByZero: cannot divide by zero"
            );
        }

        #[test]
        fn exits_the_function_scope_after_an_error() {
            let (mut interpreter, call) = prepare_call("fun f() { 1 / 0; } let result = f();");
            interpreter.enter();

            interpreter.eval(&call).unwrap_err();

            assert_eq!(interpreter.locals.len(), 1);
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

        #[rstest]
        #[case::star('*')]
        #[case::space(' ')]
        #[case::letter('A')]
        fn evaluates_character_expr(#[case] character: char) {
            let expr = Expr::new_character(character);
            let value = eval_expr(&expr).unwrap().unwrap_value();

            assert_eq!(value, Value::Character(character));
        }

        #[rstest]
        #[case::unary("-empty()")]
        #[case::binary_left("empty() + 1")]
        #[case::binary_right("1 + empty()")]
        fn reports_nil_operator_operand(#[case] expr: &str) {
            let source = format!("fun empty() {{}}\nfun main() {{ {expr}; }}");

            let error = Interpreter::interpret(&source).unwrap_err();

            assert_eq!(
                error.to_string(),
                "[line 2] ExpectedValue: expected a value, found nil"
            );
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
        #[case::neg_character(
            Op::Neg,
            Expr::new_character('*'),
            "[line 1] ValueConversionError: unable to convert * to integer"
        )]
        #[case::not_character(
            Op::Not,
            Expr::new_character('*'),
            "[line 1] ValueConversionError: unable to convert * to boolean"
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
        #[case::eq_true(Op::Eq, '*', '*', true)]
        #[case::eq_false(Op::Eq, '*', '#', false)]
        #[case::ne_true(Op::Ne, '*', '#', true)]
        #[case::ne_false(Op::Ne, '*', '*', false)]
        fn evaluates_character_comparison(
            #[case] op: Op,
            #[case] left: char,
            #[case] right: char,
            #[case] expected: bool,
        ) {
            let expr = Expr::new_binary(Expr::new_character(left), op, Expr::new_character(right));

            let result = eval_expr(&expr).unwrap().unwrap_value();

            assert_eq!(result, Value::Boolean(expected));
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
        #[case::character_add(Expr::new_character('*'), Op::Add, Expr::new_integer(1))]
        #[case::boolean_right(Expr::new_bool(true), Op::Or, Expr::new_integer(1))]
        #[case::mixed_equality(Expr::new_character('*'), Op::Eq, Expr::new_integer(42))]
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
