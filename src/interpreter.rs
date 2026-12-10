use std::collections::HashMap;
use std::fmt::{self, Display};
use std::ops::Not;

use crate::ast::expr::{BinaryExpr, Expr, ExprKind, Op, UnaryExpr};
use crate::ast::stmt::Stmt;
use crate::ast::{NodeId, SourceLines};
use crate::error::{KindContext, Located};
use crate::parse;
use crate::resolver::{Resolution, resolve};
use crate::value::{self, Value};

pub fn interpret(source: &str) -> color_eyre::Result<()> {
    let ast = parse(source)?;
    let res = resolve(&ast)?;
    let (stmts, lines) = ast.into_parts();

    let mut runner = Interpreter::new(res, lines);
    for stmt in stmts {
        runner.exec(&stmt)?;
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    ValueConversion(#[from] value::Error),
    IntegerOverflow,
    DivisionByZero,
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::ValueConversion(error) => error.kind(),
            Self::IntegerOverflow => "IntegerOverflow",
            Self::DivisionByZero => "DivisionByZero",
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.kind())?;
        match self {
            Self::ValueConversion(error) => Display::fmt(error, f),
            Self::IntegerOverflow => f.write_str("result is outside the i64 range"),
            Self::DivisionByZero => f.write_str("cannot divide by zero"),
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
#[cfg_attr(test, derive(Default))]
struct Interpreter {
    globals: HashMap<String, Value>,
    locals: Vec<HashMap<String, Value>>,
    resolution: Resolution,
    lines: SourceLines,
}

impl Interpreter {
    fn new(resolution: Resolution, lines: SourceLines) -> Self {
        Self {
            globals: HashMap::new(),
            locals: Vec::new(),
            resolution,
            lines,
        }
    }

    fn exec(&mut self, stmt: &Stmt) -> Result<()> {
        todo!()
    }

    fn eval(&mut self, expr: &Expr) -> Result<Value> {
        let id = expr.id();
        let val = match expr.kind() {
            ExprKind::Integer(n) => (*n).into(),
            ExprKind::Boolean(b) => (*b).into(),
            ExprKind::Ident(_) => todo!(),
            ExprKind::Unary(u) => self.eval_unary_expr(u, id)?,
            ExprKind::Binary(b) => self.eval_binary_expr(b)?,
            ExprKind::Call(_) => todo!(),
        };

        Ok(val)
    }

    fn eval_unary_expr(&mut self, expr: &UnaryExpr, id: NodeId) -> Result<Value> {
        let right = self.eval(&expr.operand)?;

        let result = match expr.op {
            Op::Neg => i64::try_from(right)?
                .checked_neg()
                .ok_or(Error::IntegerOverflow)?
                .into(),
            Op::Not => bool::try_from(right)?.not().into(),
            op => unreachable!("invalid unary operator {op:?}"),
        };

        Ok(result)
    }

    fn eval_binary_expr(&mut self, expr: &BinaryExpr) -> Result<Value> {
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

        let left = self.eval(&expr.left)?;
        let right = self.eval(&expr.right)?;

        let result = match expr.op {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::neg_positive(Op::Neg, Expr::new_integer(42), Value::Integer(-42))]
    #[case::neg_negative(Op::Neg, Expr::new_integer(-42), Value::Integer(42))]
    #[case::neg_zero(Op::Neg, Expr::new_integer(0), Value::Integer(0))]
    #[case::not_true(Op::Not, Expr::new_bool(true), Value::Boolean(false))]
    #[case::not_false(Op::Not, Expr::new_bool(false), Value::Boolean(true))]
    fn evaluates_unary_expr(#[case] op: Op, #[case] operand: Expr, #[case] expected: Value) {
        let expr = Expr::new_unary(op, operand);

        assert_eq!(Interpreter::default().eval(&expr).unwrap(), expected);
    }

    #[rstest]
    #[case::neg_boolean(
        Op::Neg,
        Expr::new_bool(true),
        "ValueConversionError: unable to convert true to integer"
    )]
    #[case::not_integer(
        Op::Not,
        Expr::new_integer(42),
        "ValueConversionError: unable to convert 42 to boolean"
    )]
    fn reports_invalid_unary_expr(#[case] op: Op, #[case] operand: Expr, #[case] expected: &str) {
        let expr = Expr::new_unary(op, operand);

        let error = Interpreter::default().eval(&expr).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }

    #[test]
    fn reports_negation_overflow() {
        let expr = Expr::new_unary(Op::Neg, Expr::new_integer(i64::MIN));

        let error = Interpreter::default().eval(&expr).unwrap_err();
        assert!(matches!(error, Error::IntegerOverflow));
        assert_eq!(
            error.to_string(),
            "IntegerOverflow: result is outside the i64 range"
        );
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

        let result = Interpreter::default().eval(&expr).unwrap();
        assert_eq!(result, Value::Integer(expected));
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

        let result = Interpreter::default().eval(&expr).unwrap();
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

        let result = Interpreter::default().eval(&expr).unwrap();
        assert_eq!(result, Value::Boolean(expected));
    }

    #[rstest]
    #[case::arithmetic_left(Expr::new_bool(true), Op::Add, Expr::new_integer(1))]
    #[case::arithmetic_right(Expr::new_integer(1), Op::Add, Expr::new_bool(true))]
    #[case::comparison(Expr::new_bool(true), Op::Eq, Expr::new_bool(true))]
    #[case::boolean_left(Expr::new_integer(1), Op::And, Expr::new_bool(true))]
    #[case::boolean_right(Expr::new_bool(true), Op::Or, Expr::new_integer(1))]
    fn rejects_invalid_binary_operands(#[case] left: Expr, #[case] op: Op, #[case] right: Expr) {
        let expr = Expr::new_binary(left, op, right);

        let error = Interpreter::default().eval(&expr).unwrap_err();
        assert!(matches!(error, Error::ValueConversion(_)));
    }

    #[rstest]
    #[case::add(Op::Add, i64::MAX, 1)]
    #[case::sub(Op::Sub, i64::MIN, 1)]
    #[case::mul(Op::Mul, i64::MAX, 2)]
    #[case::div(Op::Div, i64::MIN, -1)]
    fn reports_binary_overflow(#[case] op: Op, #[case] left: i64, #[case] right: i64) {
        let expr = Expr::new_binary(left.into(), op, right.into());

        let error = Interpreter::default().eval(&expr).unwrap_err();
        assert!(matches!(error, Error::IntegerOverflow));
    }

    #[test]
    fn reports_division_by_zero() {
        let expr = Expr::new_binary(Expr::new_integer(42), Op::Div, Expr::new_integer(0));

        let error = Interpreter::default().eval(&expr).unwrap_err();
        assert!(matches!(error, Error::DivisionByZero));
    }
}
