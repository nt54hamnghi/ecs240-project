use std::iter::Peekable;

use color_eyre::Section;
use color_eyre::eyre::{Report, eyre};

use crate::ast::expr::{self, Expr, Op};
use crate::ast::stmt::{Block, Stmt};
use crate::error::{AlphaContext, KindContext, Located};
use crate::lexer::{self, Lexer};
use crate::token::{Token, TokenKind};

pub fn parse(source: &str) -> color_eyre::Result<Vec<Stmt>> {
    let mut parser = Parser::new(source);
    parser.parse()
}

fn collect_errors(errors: Vec<Report>) -> Report {
    errors
        .into_iter()
        .fold(eyre!("failed to parse Alpha source"), |report, error| {
            report.section(format!("{error:#}"))
        })
}

// This parser uses Pratt parsing, following the approach described at:
// https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html
#[derive(Debug)]
struct Parser<'src> {
    lexer: Lexer<'src>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unexpected end of input")]
    UnexpectedEOF,
    #[error("{message}")]
    Syntax { message: String },
}

impl Error {
    fn syntax(message: &'static str) -> Self {
        Error::Syntax {
            message: message.into(),
        }
    }

    fn unexpect_token(want: TokenKind, actual: TokenKind) -> Self {
        let msg = format!("expected {want:?}, found {actual:?}");
        Error::Syntax { message: msg }
    }
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::UnexpectedEOF => "UnexpectedEOF",
            Self::Syntax { .. } => "SyntaxError",
        }
    }
}

impl<'src> Parser<'src> {
    pub fn new(source: &'src str) -> Self {
        Self {
            lexer: Lexer::new(source),
        }
    }

    pub fn parse(mut self) -> color_eyre::Result<Vec<Stmt>> {
        let (prog, errors) = self.prog();
        if !errors.is_empty() {
            return Err(collect_errors(errors));
        }
        Ok(prog)
    }

    pub fn analyze(mut self) -> (Vec<Stmt>, Vec<Report>) {
        self.prog()
    }

    fn prog(&mut self) -> (Vec<Stmt>, Vec<Report>) {
        let mut prog = Vec::new();
        let mut errors = Vec::new();
        loop {
            match self.check_end() {
                Ok(at_end) if at_end => break,
                Ok(_) => match self.stmt() {
                    Ok(stmt) => prog.push(stmt),
                    Err(err) => {
                        errors.push(err);
                        errors.extend(self.synchronize());
                    }
                },
                Err(err) => {
                    errors.push(err);
                    self.lexer.next();
                }
            }
        }
        (prog, errors)
    }

    /// Recovers after a statement parsing error.
    ///
    /// This method skips tokens until it encounters a statement boundary,
    /// allowing the parser to resume with the next statement and keep
    /// parsing valid statements and report additional errors in the
    /// same pass.
    fn synchronize(&mut self) -> Vec<Report> {
        let mut errors = Vec::new();
        loop {
            let Some(token) = self.peek() else {
                break;
            };

            match token {
                Ok(token) => match token.kind {
                    TokenKind::Semicolon => {
                        self.lexer.next();
                        break;
                    }
                    TokenKind::RightBrace
                    | TokenKind::Let
                    | TokenKind::If
                    | TokenKind::Loop
                    | TokenKind::Break
                    | TokenKind::Fun
                    | TokenKind::Return
                    | TokenKind::EOF => break,
                    _ => {
                        self.lexer.next();
                    }
                },
                Err(err) => {
                    errors.push(Report::from(err.clone()));
                    self.lexer.next();
                }
            }
        }
        errors
    }

    // Choose between block-stmt and func-stmt
    fn stmt(&mut self) -> color_eyre::Result<Stmt> {
        if self.check_kind(TokenKind::Fun)? {
            self.fun_stmt()
        } else if self.check_kind(TokenKind::Let)? {
            self.let_stmt()
        } else {
            let error = match self.lexer.next().transpose()? {
                None => Error::UnexpectedEOF.into(),
                Some(t) => Error::syntax("only 'let' or 'fun' are allowed as top-level items")
                    .at(t.line, t.lexeme)
                    .into(),
            };
            Err(error)
        }
    }

    // Parse a group of statements inside { } (block)
    pub fn block_stmt(&mut self) -> color_eyre::Result<Vec<Stmt>> {
        // Consume the left brace
        self.expect(TokenKind::LeftBrace)?;

        let mut stmts = Vec::new();
        // Parse all statements until the right brace or EOF
        while self.check_if(|t| !matches!(t.kind, TokenKind::RightBrace | TokenKind::EOF))? {
            stmts.push(self.item_stmt()?);
        }

        // Consume the right brace
        self.expect(TokenKind::RightBrace)?;

        // Construct and return the block
        Ok(stmts)
    }

    // Parse an individual item of statement
    pub fn item_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse expression statements (those followed by ;)
    pub fn expr_stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    // Parse variable declarations
    pub fn let_stmt(&mut self) -> color_eyre::Result<Stmt> {
        //         let let_token = self.lexer.next().unwrap()?;
        //         assert_eq!(let_token.kind, TokenKind::Let);
        //         let line = let_token.line;
        //
        //         let mut names = vec![self.identifier(line)?];
        //         while self.check(TokenKind::Comma)? {
        //             let _ = self.lexer.next();
        //             names.push(self.identifier(line)?);
        //         }
        //
        //         let init = if self.check(TokenKind::Equal)? {
        //             let _ = self.lexer.next();
        //             Some(self.expr()?)
        //         } else {
        //             None
        //         };
        //
        //         self.consume(TokenKind::Semicolon, line)?;
        //         Ok(Stmt::new_let(names, init))
        todo!()
    }

    // Parse variable assignments
    pub fn assign_stmt(&mut self) -> color_eyre::Result<Stmt> {
        let name_token = self
            .consume_kind(TokenKind::Ident)?
            .ok_or(Error::UnexpectedEOF.at_line(self.line()))?;
        self.expect(TokenKind::Equal)?;
        let value = self.expr()?;
        self.expect(TokenKind::Semicolon)?;

        Ok(Stmt::new_assign(name_token.lexeme.to_owned(), value))
    }

    // Parse If-else statements
    pub fn if_stmt(&mut self) -> color_eyre::Result<Stmt> {
        self.expect(TokenKind::If)?;
        self.expect(TokenKind::LeftParen)?;
        let cond = self.expr()?;
        self.expect(TokenKind::RightParen)?;
        let then_block = self.block_stmt()?;
        let else_block = if self.check_kind(TokenKind::Else)? {
            let _ = self.lexer.next();
            Some(self.block_stmt()?)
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
            if self.check_end()? {
                break;
            }
            // `unwrap` is OK here because the lexer has not been exhausted.
            let token = self.peek().unwrap().unwrap();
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
        self.expect(TokenKind::RightParen)
            .map_err(|_| Error::syntax("expected ')' to close the parenthesized expression"))?;
        Ok(expr)
    }

    fn line(&self) -> usize {
        self.lexer.line()
    }

    /// Returns the next token without advancing the underlying lexer.
    fn peek(&self) -> Option<Result<Token<'src>, Located<lexer::Error>>> {
        // This simulates peeking by cloning the lexer and advancing the clone.
        // This apreserves access to the underlying [`Lexer`], which would otherwise
        // be inaccessible if ownership were transferred to a [`Peekable`] wrapper.
        //
        // The drawback of this is we lose the benefit of caching and have to
        // clone the lexer on every peek. However, the [`Lexer`] only holds
        // lightweight state, so the cost of cloning is acceptable.
        self.lexer.clone().next()
    }

    /// Checks whether the next token satisfies `pred` without consuming it.
    ///
    /// Returns `false` if the stream is exhausted and propagates lexer errors.
    fn check_if(&mut self, pred: impl FnOnce(&Token<'src>) -> bool) -> color_eyre::Result<bool> {
        match self.peek() {
            Some(Ok(t)) => Ok(pred(&t)),
            Some(Err(e)) => Err(Report::from(e.clone())),
            None => Ok(false),
        }
    }

    /// Checks whether the next token has the given kind without consuming it.
    ///
    /// Returns `false` if the stream is exhausted and propagates lexer errors.
    fn check_kind(&mut self, kind: TokenKind) -> color_eyre::Result<bool> {
        self.check_if(|token| token.kind == kind)
    }

    /// Checks whether the next token is EOF or the stream is exhausted
    /// without consuming any token.
    fn check_end(&mut self) -> color_eyre::Result<bool> {
        Ok(!self.check_if(|token| token.kind != TokenKind::EOF)?)
    }

    /// Consumes and returns the next token only if it satisfies `pred`.
    ///
    /// Returns `None` if the predicate fails or the stream is exhausted.
    fn consume_if(
        &mut self,
        pred: impl FnOnce(&Token<'src>) -> bool,
    ) -> color_eyre::Result<Option<Token<'src>>> {
        if !self.check_if(pred)? {
            return Ok(None);
        }
        Ok(self.lexer.next().transpose()?)
    }

    /// Consumes and returns the next token only if it has the given kind.
    ///
    /// Returns `None` if the kind differs or the stream is exhausted.
    fn consume_kind(&mut self, kind: TokenKind) -> color_eyre::Result<Option<Token<'src>>> {
        self.consume_if(|token| token.kind == kind)
    }

    /// Requires and consumes the next token of the given kind.
    ///
    /// Reports [`Error::Syntax`] at `line` if the next token has a
    /// different kind, or [`Error::UnexpectedEOF`] if the stream is exhausted.
    /// Leaves a mismatched token in place and propagates lexer errors.
    fn expect(&mut self, kind: TokenKind) -> color_eyre::Result<()> {
        let error = match self.peek() {
            None => Error::UnexpectedEOF,
            Some(Err(e)) => return Err(e.clone().into()),
            Some(Ok(t)) => {
                if t.kind == kind {
                    self.lexer.next();
                    return Ok(());
                }
                Error::unexpect_token(kind, t.kind)
            }
        };
        Err(error.at_line(self.line()).into())
    }

    fn identifier(&mut self, line: usize) -> color_eyre::Result<String> {
        //         let token = self
        //             .lexer
        //             .next()
        //             .ok_or_else(|| Error::UnexpectedEOF.at_line(line))??;
        //
        //         if token.kind == TokenKind::EOF {
        //             return Err(Error::UnexpectedEOF.at_line(line).into());
        //         }
        //
        //         if token.kind != TokenKind::Ident {
        //             let err = Error::UnexpectedToken {
        //                 want: TokenKind::Ident,
        //                 actual: token.kind,
        //             }
        //             .at_line(line);
        //             return Err(err.into());
        //         }
        //         Ok(token.lexeme.to_owned())

        todo!()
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

        assert_eq!(error.kind(), "SyntaxError");
        assert_eq!(
            error.to_string(),
            "expected ')' to close the parenthesized expression"
        );
    }

    #[rstest]
    #[case::pred_pass("foo", true)]
    #[case::pred_fail("bar", false)]
    fn check_if_leaves_the_next_token_in_place(#[case] lexeme: &str, #[case] expected: bool) {
        let mut parser = Parser::new("foo");

        assert_eq!(parser.check_if(|t| t.lexeme == lexeme).unwrap(), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, "foo");
    }

    #[rstest]
    #[case::kind_match(TokenKind::Let, true)]
    #[case::kind_diff(TokenKind::If, false)]
    fn check_kind_leaves_the_next_token_in_place(#[case] kind: TokenKind, #[case] expected: bool) {
        let mut parser = Parser::new("let");

        assert_eq!(parser.check_kind(kind).unwrap(), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
    }

    #[rstest]
    #[case::before_token(0, false, Some(TokenKind::Let))]
    #[case::at_eof(1, true, Some(TokenKind::EOF))]
    #[case::exhausted(2, true, None)]
    fn check_end_detects_eof_and_exhaustion(
        #[case] consumed: usize,
        #[case] expected: bool,
        #[case] next: Option<TokenKind>,
    ) {
        let mut parser = Parser::new("let");
        for _ in 0..consumed {
            parser.lexer.next().unwrap().unwrap();
        }

        assert_eq!(parser.check_end().unwrap(), expected);
        assert_eq!(parser.lexer.next().map(|t| t.unwrap().kind), next);
    }

    #[rstest]
    #[case::pred_pass("foo", Some("foo"), "bar")]
    #[case::pred_fail("bar", None, "foo")]
    fn consume_if_advances_only_when_the_predicate_matches(
        #[case] lexeme: &str,
        #[case] expected: Option<&str>,
        #[case] next: &str,
    ) {
        let mut parser = Parser::new("foo bar");

        let token = parser.consume_if(|t| t.lexeme == lexeme).unwrap();
        assert_eq!(token.map(|t| t.lexeme), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, next);
    }

    #[rstest]
    #[case::kind_match(TokenKind::Let, Some(TokenKind::Let), TokenKind::If)]
    #[case::kind_diff(TokenKind::If, None, TokenKind::Let)]
    fn consume_kind_advances_only_when_the_kind_matches(
        #[case] kind: TokenKind,
        #[case] expected: Option<TokenKind>,
        #[case] next: TokenKind,
    ) {
        let mut parser = Parser::new("let if");

        let token = parser.consume_kind(kind).unwrap();
        assert_eq!(token.map(|t| t.kind), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().kind, next);
    }

    #[rstest]
    #[case::kind_match(TokenKind::Let, Ok(()))]
    #[case::kind_diff(
        TokenKind::If,
        Err("[line 1] SyntaxError: expected If, found Let".to_owned()),
    )]
    fn expect_kind_requires_the_given_kind(
        #[case] kind: TokenKind,
        #[case] expected: Result<(), String>,
    ) {
        let mut parser = Parser::new("let");

        let result = parser.expect(kind).map_err(|e| e.to_string());
        assert_eq!(result, expected);
    }

    #[rstest]
    #[case::empty_blocks("if (ready) {} else {}", vec![], vec![])]
    fn parses_if_statement_with_else(
        #[case] source: &str,
        #[case] then_block: Block,
        #[case] else_block: Block,
    ) {
        let mut parser = Parser::new(source);
        let ident = Expr::Ident("ready".to_owned());
        let expected = Stmt::new_if(ident, then_block, Some(else_block));

        assert_eq!(parser.if_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::empty_block("if (ready) {}", vec![])]
    fn parses_if_statement_without_else(#[case] source: &str, #[case] then_block: Block) {
        let mut parser = Parser::new(source);
        let ident = Expr::Ident("ready".to_owned());
        let expected = Stmt::new_if(ident, then_block, None);

        assert_eq!(parser.if_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::missing_opening_paren("if ready) {}", "expected LeftParen, found Ident")]
    #[case::missing_closing_paren("if (ready {}", "expected RightParen, found LeftBrace")]
    #[case::missing_then_block("if (ready)", "expected LeftBrace, found EOF")]
    #[case::missing_else_block("if (ready) {} else", "expected LeftBrace, found EOF")]
    fn reports_malformed_if_statement(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.if_stmt().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("[line 1] SyntaxError: {message}")
        );
    }

    #[rstest]
    #[case::empty("{}", vec![], TokenKind::EOF)]
    fn parses_block(#[case] source: &str, #[case] expected: Block, #[case] next: TokenKind) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.block_stmt().unwrap(), expected);
        assert!(parser.check_kind(next).unwrap());
    }

    #[rstest]
    #[case::missing_opening_brace("}", "expected LeftBrace, found RightBrace")]
    #[case::missing_closing_brace("{", "expected RightBrace, found EOF")]
    fn reports_malformed_block(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.block_stmt().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("[line 1] SyntaxError: {message}")
        );
    }

    #[rstest]
    #[case::semicolon("junk ; 42 let", TokenKind::Integer, 0)]
    #[case::statement_start("junk let", TokenKind::Let, 0)]
    #[case::closing_brace("junk }", TokenKind::RightBrace, 0)]
    #[case::end_of_input("junk", TokenKind::EOF, 0)]
    #[case::lexer_error("@ ; let", TokenKind::Let, 1)]
    fn synchronizes_after_statement_error(
        #[case] source: &str,
        #[case] next: TokenKind,
        #[case] error_count: usize,
    ) {
        let mut parser = Parser::new(source);
        let errors = parser.synchronize();

        assert_eq!(errors.len(), error_count);
        assert!(parser.check_kind(next).unwrap());
    }

    //     #[test]
    //     fn parses_let_with_one_name_and_no_value() {
    //         let mut parser = Parser::new("let x;");
    //         let expected = Stmt::new_let(vec!["x".to_owned()], None);
    //         assert_eq!(parser.let_stmt().unwrap(), expected);
    //     }
    //
    //     #[test]
    //     fn parses_let_with_value() {
    //         let mut parser = Parser::new("let x = 1 + 2;");
    //         let expected = Stmt::new_let(
    //             vec!["x".to_owned()],
    //             Some(Expr::new_binary(
    //                 Expr::Integer(1),
    //                 Op::Add,
    //                 Expr::Integer(2),
    //             )),
    //         );
    //         assert_eq!(parser.let_stmt().unwrap(), expected);
    //     }
    //
    //     #[test]
    //     fn parses_let_with_multiple_names() {
    //         let mut parser = Parser::new("let a, b, c = true;");
    //         let expected = Stmt::new_let(
    //             vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
    //             Some(Expr::Boolean(true)),
    //         );
    //         assert_eq!(parser.let_stmt().unwrap(), expected);
    //     }
    //
    //     #[rstest]
    //     #[case::missing_name("let = 1;")]
    //     #[case::missing_name_after_comma("let a, = 1;")]
    //     #[case::missing_semicolon("let a = 1")]
    //     fn reports_invalid_let(#[case] source: &str) {
    //         let mut parser = Parser::new(source);
    //         assert!(parser.let_stmt().is_err());
    //     }

    #[test]
    fn parses_assignment() {
        let mut parser = Parser::new("x = x * 2;");
        let expected = Stmt::new_assign(
            "x".to_owned(),
            Expr::new_binary(Expr::Ident("x".to_owned()), Op::Mul, Expr::Integer(2)),
        );

        assert_eq!(parser.assign_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::missing_equal("x 1;", "expected Equal, found Integer")]
    #[case::missing_semicolon("x = 1", "expected Semicolon, found EOF")]
    fn reports_invalid_assignment(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.assign_stmt().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("[line 1] SyntaxError: {message}")
        );
    }
}
