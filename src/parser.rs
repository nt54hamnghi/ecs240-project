use std::iter::Peekable;

use crate::ast::expr::{self, Expr, Op};
use crate::ast::stmt::{Block, Stmt};
use crate::error::{AlphaContext, KindContext};
use crate::lexer::Lexer;
use crate::token::{Token, TokenKind};

pub fn parse(source: &str) -> color_eyre::Result<Vec<Stmt>> {
    if source.is_empty() {
        return Ok(vec![]);
    }
    let mut parser = Parser::new(source);
    parser.prog()
}

// This parser uses Pratt parsing, following the approach described at:
// https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html
#[derive(Debug)]
struct Parser<'src> {
    lexer: Peekable<Lexer<'src>>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unexpected end of input")]
    UnexpectedEOF,
    #[error("expected {want:?}, found {actual:?}")]
    UnexpectedToken { want: TokenKind, actual: TokenKind },
    #[error("{data}")]
    Custom {
        kind: &'static str,
        data: &'static str,
    },
}

impl Error {
    fn custom(kind: &'static str, data: &'static str) -> Error {
        Error::Custom { kind, data }
    }
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::UnexpectedEOF => "UnexpectedEOF",
            Self::UnexpectedToken { .. } => "UnexpectedToken",
            Self::Custom { kind, .. } => kind,
        }
    }
}

impl<'src> Parser<'src> {
    fn new(source: &'src str) -> Self {
        Self {
            lexer: Lexer::new(source).peekable(),
        }
    }

    fn prog(&mut self) -> color_eyre::Result<Vec<Stmt>> {
        todo!()
    }

    // Choose between block-stmt and func-stmt
    fn stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse a group of statements inside { } (block)
    pub fn block(&mut self) -> color_eyre::Result<Vec<Stmt>> {
        todo!()
    }

    // Parse expression statements (those followed by ;)
    pub fn expr_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse variable declarations
    pub fn let_stmt(&mut self) -> color_eyre::Result<Stmt> {
        let let_token = self.lexer.next().unwrap()?;
        assert_eq!(let_token.kind, TokenKind::Let);
        let line = let_token.line;

        let mut names = vec![self.identifier(line)?];
        while self.check(TokenKind::Comma)? {
            let _ = self.lexer.next();
            names.push(self.identifier(line)?);
        }

        let init = if self.check(TokenKind::Equal)? {
            let _ = self.lexer.next();
            Some(self.expr()?)
        } else {
            None
        };

        self.consume(TokenKind::Semicolon, line)?;
        Ok(Stmt::new_let(names, init))
    }

    // Parse variable assignments
    pub fn assign_stmt(&mut self) -> color_eyre::Result<Stmt> {
        let name_token = self.lexer.next().unwrap()?;
        assert_eq!(name_token.kind, TokenKind::Ident);
        let line = name_token.line;

        self.consume(TokenKind::Equal, line)?;
        let value = self.expr()?;
        self.consume(TokenKind::Semicolon, line)?;

        Ok(Stmt::new_assign(name_token.lexeme.to_owned(), value))
    }

    // Parse If-else statements
    pub fn if_stmt(&mut self) -> color_eyre::Result<Stmt> {
        let if_token = self.lexer.next().unwrap()?;
        assert_eq!(if_token.kind, TokenKind::If);
        let line = if_token.line;

        self.consume(TokenKind::LeftParen, line)?;
        let cond = self.expr()?;
        self.consume(TokenKind::RightParen, line)?;

        let then_block = Block::new(self.block()?);

        let else_block = if self.check(TokenKind::Else)? {
            let _ = self.lexer.next();
            Some(Block::new(self.block()?))
        } else {
            None
        };

        Ok(Stmt::new_if(cond, then_block, else_block))
    }

    // Parse loop statement
    pub fn loop_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse break statement
    pub fn break_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse return statement
    pub fn return_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse a function declaration
    pub fn fun_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse function parameters
    // Returns Vec<String> instead of Stmt because parameters are simply a collection of identifiers, not statements
    pub fn params(&mut self) -> color_eyre::Result<Vec<String>> {
        todo!()
    }

    fn expr(&mut self) -> color_eyre::Result<Expr> {
        self.expr_bp(0)
    }

    fn expr_bp(&mut self, min_bp: usize) -> color_eyre::Result<Expr> {
        // `unwrap` is OK here as the lexer always yields an EOF token before returning `None`.
        // Reaching `None` here indicates a bug in the parser, which should stop at EOF.
        let token = self.lexer.next().unwrap()?;

        let mut lhs = match token.kind {
            TokenKind::EOF => todo!(),
            TokenKind::Integer => self.integer(token),
            TokenKind::True | TokenKind::False => self.boolean(token),
            TokenKind::Ident => self.ident(token),
            TokenKind::LeftParen => self.group(token)?,
            TokenKind::Minus | TokenKind::Bang => {
                // `unwrap` is OK because the token is known to be `-` or `!`,
                // so it must have a prefix rule.
                let Rule { op, rbp, .. } = token.prefix_rule().unwrap();
                let expr = self.expr_bp(rbp.unwrap())?;
                Expr::new_unary(op, expr)
            }
            _ => unreachable!("invalid expression token '{}'", token.lexeme),
        };

        loop {
            if self.at_end()? {
                break;
            }
            // `unwrap` is OK here because the lexer has not been exhausted.
            let token = self.lexer.peek().unwrap().as_ref().unwrap();
            let Some(Rule { op, lbp, rbp }) = token.infix_rule() else {
                break;
            };
            if lbp.unwrap() < min_bp {
                break;
            }
            // consume the op token
            let _ = self.lexer.next();
            let rhs = self.expr_bp(rbp.unwrap())?;
            lhs = Expr::new_binary(lhs, op, rhs);
        }

        Ok(lhs)
    }

    fn integer(&mut self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Integer);
        // unwrap is OK because the lexer should only produce
        // lexemes containing valid i64 integer literals.
        token.lexeme.parse::<i64>().unwrap().into()
    }

    fn boolean(&mut self, token: Token) -> Expr {
        assert!(matches!(token.kind, TokenKind::True | TokenKind::False));
        (token.kind == TokenKind::True).into()
    }

    fn ident(&self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Ident);
        Expr::Ident(token.lexeme.to_owned())
    }

    fn group(&mut self, token: Token) -> color_eyre::Result<Expr> {
        let expr = self.expr_bp(0)?;
        self.consume(TokenKind::RightParen, token.line)
            .map_err(|_| {
                Error::custom(
                    "MissingClosingParen",
                    "expected ')' to close the parenthesized expression",
                )
            })?;
        Ok(expr)
    }

    fn consume(&mut self, kind: TokenKind, line: usize) -> color_eyre::Result<()> {
        let token = self
            .lexer
            .next()
            .ok_or_else(|| Error::UnexpectedEOF.at_line(line))??;

        if token.kind == TokenKind::EOF {
            return Err(Error::UnexpectedEOF.at_line(line).into());
        }

        if token.kind != kind {
            let err = Error::UnexpectedToken {
                want: kind,
                actual: token.kind,
            }
            .at_line(line);
            return Err(err.into());
        }
        Ok(())
    }

    fn identifier(&mut self, line: usize) -> color_eyre::Result<String> {
        let token = self
            .lexer
            .next()
            .ok_or_else(|| Error::UnexpectedEOF.at_line(line))??;

        if token.kind == TokenKind::EOF {
            return Err(Error::UnexpectedEOF.at_line(line).into());
        }

        if token.kind != TokenKind::Ident {
            let err = Error::UnexpectedToken {
                want: TokenKind::Ident,
                actual: token.kind,
            }
            .at_line(line);
            return Err(err.into());
        }
        Ok(token.lexeme.to_owned())
    }

    fn check(&mut self, kind: TokenKind) -> color_eyre::Result<bool> {
        let Some(token) = self.lexer.peek().cloned() else {
            return Ok(false);
        };

        let res = token.map(|t| t.kind == kind)?;
        Ok(res)
    }

    fn at_end(&mut self) -> color_eyre::Result<bool> {
        let Some(token) = self.lexer.peek().cloned() else {
            return Ok(true);
        };

        let res = token.map(|t| t.kind == TokenKind::EOF)?;
        Ok(res)
    }
}

#[derive(Debug)]
struct Rule {
    op: Op,
    lbp: Option<usize>,
    rbp: Option<usize>,
}

impl Token<'_> {
    fn prefix_rule(&self) -> Option<Rule> {
        let op = match self.kind {
            TokenKind::Minus => Op::Neg,
            TokenKind::Bang => Op::Not,
            _ => return None,
        };

        Some(Rule {
            op,
            lbp: None,
            // Bind tighter than every infix operator.
            rbp: Some(13),
        })
    }

    fn infix_rule(&self) -> Option<Rule> {
        let (op, lbp, rbp) = match self.kind {
            // Logical OR
            TokenKind::Pipe => (Op::Or, 1, 2),
            // Logical AND
            TokenKind::Ampersand => (Op::And, 3, 4),
            // Equality
            TokenKind::EqualEqual => (Op::Eq, 5, 6),
            TokenKind::BangEqual => (Op::Ne, 5, 6),
            // Comparisons
            TokenKind::Greater => (Op::Gt, 7, 8),
            TokenKind::GreaterEqual => (Op::Ge, 7, 8),
            TokenKind::Less => (Op::Lt, 7, 8),
            TokenKind::LessEqual => (Op::Le, 7, 8),
            // Addition and subtraction
            TokenKind::Plus => (Op::Add, 9, 10),
            TokenKind::Minus => (Op::Sub, 9, 10),
            // Multiplication and division
            TokenKind::Star => (Op::Mul, 11, 12),
            TokenKind::Slash => (Op::Div, 11, 12),
            _ => return None,
        };

        Some(Rule {
            op,
            lbp: Some(lbp),
            rbp: Some(rbp),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Located;
    use rstest::rstest;

    #[rstest]
    #[case::integer("42", Expr::Integer(42))]
    #[case::true_literal("true", Expr::Boolean(true))]
    #[case::false_literal("false", Expr::Boolean(false))]
    #[case::ident("item", Expr::Ident("item".to_owned()))]
    #[case::grouped_integer("(42)", Expr::Integer(42))]
    #[case::grouped_true("(true)", Expr::Boolean(true))]
    #[case::grouped_false("(false)", Expr::Boolean(false))]
    #[case::grouped_ident("(item)", Expr::Ident("item".to_owned()))]
    fn parses_primary_expression(#[case] source: &str, #[case] expected: Expr) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[rstest]
    #[case::negation("-a", Op::Neg)]
    #[case::logical_not("!a", Op::Not)]
    fn parses_unary_expression(#[case] source: &str, #[case] op: Op) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_unary(op, Expr::Ident("a".to_owned()));

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[rstest]
    #[case::add("a + b", Op::Add)]
    #[case::subtract("a - b", Op::Sub)]
    #[case::multiply("a * b", Op::Mul)]
    #[case::divide("a / b", Op::Div)]
    #[case::equal("a == b", Op::Eq)]
    #[case::not_equal("a != b", Op::Ne)]
    #[case::greater("a > b", Op::Gt)]
    #[case::greater_equal("a >= b", Op::Ge)]
    #[case::less("a < b", Op::Lt)]
    #[case::less_equal("a <= b", Op::Le)]
    #[case::and("a & b", Op::And)]
    #[case::or("a | b", Op::Or)]
    fn parses_binary_expression(#[case] source: &str, #[case] op: Op) {
        let mut parser = Parser::new(source);
        let expected =
            Expr::new_binary(Expr::Ident("a".to_owned()), op, Expr::Ident("b".to_owned()));

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[rstest]
    #[case::add("a + b + c", Op::Add)]
    #[case::subtract("a - b - c", Op::Sub)]
    #[case::multiply("a * b * c", Op::Mul)]
    #[case::divide("a / b / c", Op::Div)]
    #[case::equal("a == b == c", Op::Eq)]
    #[case::not_equal("a != b != c", Op::Ne)]
    #[case::greater("a > b > c", Op::Gt)]
    #[case::greater_equal("a >= b >= c", Op::Ge)]
    #[case::less("a < b < c", Op::Lt)]
    #[case::less_equal("a <= b <= c", Op::Le)]
    #[case::and("a & b & c", Op::And)]
    #[case::or("a | b | c", Op::Or)]
    fn parses_binary_operators_as_left_associative(#[case] source: &str, #[case] op: Op) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_binary(
            Expr::new_binary(Expr::Ident("a".to_owned()), op, Expr::Ident("b".to_owned())),
            op,
            Expr::Ident("c".to_owned()),
        );

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[rstest]
    #[case::and_over_or("a | b & c", Op::Or, Op::And)]
    #[case::equality_over_and("a & b == c", Op::And, Op::Eq)]
    #[case::comparison_over_equality("a == b < c", Op::Eq, Op::Lt)]
    #[case::addition_over_comparison("a < b + c", Op::Lt, Op::Add)]
    #[case::multiplication_over_addition("a + b * c", Op::Add, Op::Mul)]
    fn parses_binary_operator_precedence(
        #[case] source: &str,
        #[case] outer_op: Op,
        #[case] inner_op: Op,
    ) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_binary(
            Expr::Ident("a".to_owned()),
            outer_op,
            Expr::new_binary(
                Expr::Ident("b".to_owned()),
                inner_op,
                Expr::Ident("c".to_owned()),
            ),
        );

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[test]
    fn parses_composed_expression_with_grouping() {
        let mut parser = Parser::new("-a * (b + c) / d");
        let negated = Expr::new_unary(Op::Neg, Expr::Ident("a".to_owned()));
        let sum = Expr::new_binary(
            Expr::Ident("b".to_owned()),
            Op::Add,
            Expr::Ident("c".to_owned()),
        );
        let product = Expr::new_binary(negated, Op::Mul, sum);
        let expected = Expr::new_binary(product, Op::Div, Expr::Ident("d".to_owned()));

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[test]
    fn reports_missing_closing_paren() {
        let mut parser = Parser::new("(42");
        let error = parser.expr().unwrap_err();
        let error = error.downcast_ref::<Error>().unwrap();

        assert_eq!(error.kind(), "MissingClosingParen");
        assert_eq!(
            error.to_string(),
            "expected ')' to close the parenthesized expression"
        );
    }

        #[test]
    fn parses_let_with_one_name_and_no_value() {
        let mut parser = Parser::new("let x;");
        let expected = Stmt::new_let(vec!["x".to_owned()], None);
        assert_eq!(parser.let_stmt().unwrap(), expected);
    }

    #[test]
    fn parses_let_with_value() {
        let mut parser = Parser::new("let x = 1 + 2;");
        let expected = Stmt::new_let(
            vec!["x".to_owned()],
            Some(Expr::new_binary(
                Expr::Integer(1),
                Op::Add,
                Expr::Integer(2),
            )),
        );
        assert_eq!(parser.let_stmt().unwrap(), expected);
    }

    #[test]
    fn parses_let_with_multiple_names() {
        let mut parser = Parser::new("let a, b, c = true;");
        let expected = Stmt::new_let(
            vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            Some(Expr::Boolean(true)),
        );
        assert_eq!(parser.let_stmt().unwrap(), expected);
    }

    #[rstest]
    #[case::missing_name("let = 1;")]
    #[case::missing_name_after_comma("let a, = 1;")]
    #[case::missing_semicolon("let a = 1")]
    fn reports_invalid_let(#[case] source: &str) {
        let mut parser = Parser::new(source);
        assert!(parser.let_stmt().is_err());
    }

        #[test]
    fn parses_assignment() {
        let mut parser = Parser::new("x = x * 2;");
        let expected = Stmt::new_assign(
            "x".to_owned(),
            Expr::new_binary(Expr::Ident("x".to_owned()), Op::Mul, Expr::Integer(2)),
        );
        assert_eq!(parser.assign_stmt().unwrap(), expected);
    }

    #[rstest]
    #[case::missing_equal("x 1;")]
    #[case::missing_semicolon("x = 1")]
    fn reports_invalid_assignment(#[case] source: &str) {
        let mut parser = Parser::new(source);
        assert!(parser.assign_stmt().is_err());
    }
}
