use std::iter::Peekable;

use color_eyre::Section;
use color_eyre::eyre::{Report, eyre};

use crate::ast::expr::{self, Expr, ExprKind, Op};
use crate::ast::stmt::{Block, Stmt};
use crate::error::{KindContext, Located, LocationContext};
use crate::lexer::{self, Lexer};
use crate::token::{self, Token, TokenKind};

pub fn parse(source: &str) -> color_eyre::Result<Vec<Stmt>> {
    Parser::new(source).parse()
}

pub fn analyze(source: &str) -> (Vec<Stmt>, Vec<Report>) {
    Parser::new(source).analyze()
}

fn collect_errors(errors: Vec<Report>) -> Report {
    errors
        .into_iter()
        .fold(eyre!("failed to parse Alpha source"), |report, error| {
            report.section(format!("{error}"))
        })
}

// This parser uses Pratt parsing, following the approach described at:
// https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html
#[derive(Debug)]
pub struct Parser<'src> {
    lexer: Lexer<'src>,
    in_loop: bool,
}

type Result<T> = std::result::Result<T, Located<Error>>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unexpected end of input")]
    UnexpectedEOF,
    #[error("{message}")]
    Syntax { message: String },
    #[error(transparent)]
    Lexing(#[from] lexer::Error),
}

impl KindContext for Error {
    fn kind(&self) -> &'static str {
        match self {
            Self::UnexpectedEOF => "UnexpectedEOF",
            Self::Syntax { .. } => "SyntaxError",
            Self::Lexing(error) => error.kind(),
        }
    }
}

impl From<Located<lexer::Error>> for Located<Error> {
    fn from(error: Located<lexer::Error>) -> Self {
        error.map_error(Error::Lexing)
    }
}

impl<'src> Parser<'src> {
    /// Creates a syntax error with the given message at the current line.
    fn syntax_error(&self, message: impl Into<String>) -> Located<Error> {
        Error::Syntax {
            message: message.into(),
        }
        .on(self.line())
    }

    /// Creates an unexpected end-of-input error at the current line.
    fn eof_error(&self) -> Located<Error> {
        Error::UnexpectedEOF.on(self.line())
    }
}

impl<'src> Parser<'src> {
    pub fn new(source: &'src str) -> Self {
        Self {
            lexer: Lexer::new(source),
            in_loop: false,
        }
    }

    pub fn parse(self) -> color_eyre::Result<Vec<Stmt>> {
        let (prog, errors) = self.analyze();
        if !errors.is_empty() {
            return Err(collect_errors(errors));
        }
        Ok(prog)
    }

    pub fn analyze(mut self) -> (Vec<Stmt>, Vec<Report>) {
        let (prog, errors) = self.prog();
        (prog, errors.into_iter().map(Report::from).collect())
    }

    // <prog> ::= <stmt>*
    fn prog(&mut self) -> (Vec<Stmt>, Vec<Located<Error>>) {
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
    fn synchronize(&mut self) -> Vec<Located<Error>> {
        let mut errors = Vec::new();
        while let Some(token) = self.peek() {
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
                    errors.push(err);
                    self.lexer.next();
                }
            }
        }
        errors
    }

    // <stmt> ::= <let-stmt> | <func-stmt>
    fn stmt(&mut self) -> Result<Stmt> {
        let Some(token) = self.peek().transpose()? else {
            return Err(self.eof_error());
        };
        let (res, ctx) = match token.kind {
            TokenKind::Fun => (self.fun_stmt(), "in function declaration"),
            TokenKind::Let => (self.let_stmt(), "in 'let' statement"),
            _ => {
                self.lexer.next();
                return Err(self.syntax_error("only 'let' or 'fun' are allowed as top-level items"));
            }
        };
        res.map_err(|err| err.with(ctx))
    }

    // <block-stmt> ::= "{" <item-stmt>* "}"
    pub fn block_stmt(&mut self) -> Result<Vec<Stmt>> {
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

    // <item-stmt> ::= <let-stmt> | <assign-stmt> | <if-stmt>
    //               | <loop-stmt> | <break-stmt> | <return-stmt>
    //               | <expr-stmt>
    pub fn item_stmt(&mut self) -> Result<Stmt> {
        let Some(token) = self.peek().transpose()? else {
            return Err(self.eof_error());
        };

        match token.kind {
            TokenKind::Let => self.let_stmt(),
            TokenKind::If => self.if_stmt(),
            TokenKind::Loop => self.loop_stmt(),
            TokenKind::Break => self.break_stmt(),
            TokenKind::Return => self.return_stmt(),
            TokenKind::Ident => {
                return self
                    .assign_stmt()
                    .map_err(|err| err.with("in assignment or expression statement"));
            }
            _ => {
                return self
                    .expr_stmt()
                    .map_err(|err| err.with("in expression statement"));
            }
        }
        .map_err(|err| err.with(format!("in {} statement", token.kind)))
    }

    // <expr-stmt> ::= <expr> ";"
    pub fn expr_stmt(&mut self) -> Result<Stmt> {
        let expr = self.expr()?;
        self.expect(TokenKind::Semicolon)?;

        Ok(Stmt::new_expr(expr))
    }

    // <let-stmt> ::= "let" IDENT ("," IDENT)* ";"
    //              | "let" IDENT "=" <expr> ";"
    pub fn let_stmt(&mut self) -> Result<Stmt> {
        self.expect(TokenKind::Let)?;
        let name = self.name()?;

        if self.consume_kind(TokenKind::Semicolon)?.is_some() {
            // let x;
            Ok(Stmt::new_let(vec![name], None))
        } else if self.consume_kind(TokenKind::Equal)?.is_some() {
            // let x = <expr>;
            let value = self.expr()?;
            self.expect(TokenKind::Semicolon)?;
            Ok(Stmt::new_let(vec![name], Some(value)))
        } else if self.consume_kind(TokenKind::Comma)?.is_some() {
            // let x, y, z;
            let mut names = vec![name, self.name()?];
            while self.consume_kind(TokenKind::Comma)?.is_some() {
                names.push(self.name()?);
            }
            self.expect(TokenKind::Semicolon)?;
            Ok(Stmt::new_let(names, None))
        } else {
            let error = self.syntax_error("expected ';', '=', or ',' after the variable name");
            Err(error)
        }
    }

    // <assign-stmt> ::= IDENT "=" <expr> ";"
    // Also handles <expr-stmt> when it starts with IDENT.
    pub fn assign_stmt(&mut self) -> Result<Stmt> {
        let expr = self.expr()?;
        let stmt = if matches!(expr.kind(), ExprKind::Ident(_))
            && self.consume_kind(TokenKind::Equal)?.is_some()
        {
            let ExprKind::Ident(name) = expr.into_kind() else {
                unreachable!();
            };
            let value = self.expr()?;
            Stmt::new_assign(name, value)
        } else {
            Stmt::new_expr(expr)
        };

        self.expect(TokenKind::Semicolon)?;
        Ok(stmt)
    }

    // IDENT
    fn name(&mut self) -> Result<String> {
        let token = self.expect(TokenKind::Ident)?;
        Ok(token.lexeme.to_owned())
    }

    // <if-stmt> ::= "if" "(" <expr> ")" <block-stmt> ("else" <block-stmt>)?
    pub fn if_stmt(&mut self) -> Result<Stmt> {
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

    // <loop-stmt> ::= "loop" <block-stmt>
    pub fn loop_stmt(&mut self) -> Result<Stmt> {
        let in_loop = self.in_loop;
        self.in_loop = true;
        let body = (|| {
            self.expect(TokenKind::Loop)?;
            self.block_stmt()
        })();
        self.in_loop = in_loop;

        Ok(Stmt::new_loop(body?))
    }

    // <break-stmt> ::= "break" ";"
    pub fn break_stmt(&mut self) -> Result<Stmt> {
        if !self.in_loop {
            return Err(self.syntax_error("'break' outside of a loop"));
        }

        self.expect(TokenKind::Break)?;
        self.expect(TokenKind::Semicolon)?;

        Ok(Stmt::new_break())
    }

    // <return-stmt> ::= "return" <expr>? ";"
    pub fn return_stmt(&mut self) -> Result<Stmt> {
        self.expect(TokenKind::Return)?;
        let value =
            if self.check_if(|t| !matches!(t.kind, TokenKind::Semicolon | TokenKind::EOF))? {
                Some(self.expr()?)
            } else {
                None
            };
        self.expect(TokenKind::Semicolon)?;

        Ok(Stmt::new_return(value))
    }

    // <func-stmt> ::= "fun" IDENT "(" <param>? ")" <block-stmt>
    pub fn fun_stmt(&mut self) -> Result<Stmt> {
        self.expect(TokenKind::Fun)?;
        let name = self.name()?;
        self.expect(TokenKind::LeftParen)?;
        let params = if self.consume_kind(TokenKind::RightParen)?.is_some() {
            vec![]
        } else {
            self.params()?
        };
        let body = self.block_stmt()?;
        Ok(Stmt::new_fun(name, params, body))
    }

    // <param> ::= IDENT ("," IDENT)*
    pub fn params(&mut self) -> Result<Vec<String>> {
        let mut idents = vec![self.name()?];
        while self.consume_kind(TokenKind::Comma)?.is_some() {
            idents.push(self.name()?);
        }
        self.expect(TokenKind::RightParen)?;
        Ok(idents)
    }

    // <expr> ::= <or>
    fn expr(&mut self) -> Result<Expr> {
        self.expr_bp(0).map_err(|err| err.with("in expression"))
    }

    // Pratt binding powers encode these precedence rules.
    // <or>         ::= <or> "|" <and> | <and>
    // <and>        ::= <and> "&" <equality> | <equality>
    // <equality>   ::= <equality> ("==" | "!=") <comparison> | <comparison>
    // <comparison> ::= <comparison> (">" | ">=" | "<" | "<=") <term> | <term>
    // <term>       ::= <term> ("+" | "-") <factor> | <factor>
    // <factor>     ::= <factor> ("*" | "/") <unary> | <unary>
    // <unary>      ::= ("!" | "-") <unary> | <primary>
    // <primary>    ::= INT | BOOL | IDENT | "(" <expr> ")" | <call-expr>
    fn expr_bp(&mut self, min_bp: usize) -> Result<Expr> {
        let token = self
            .lexer
            .next()
            .transpose()?
            .ok_or_else(|| self.eof_error())?;

        let mut lhs = match token.kind {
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
            kind => {
                let msg = format!("expected an expression, found {kind}");
                return Err(self.syntax_error(msg));
            }
        };

        loop {
            if self.check_end()? {
                break;
            }
            // `unwrap` is OK here because the lexer has not been exhausted.
            let token = self.peek().unwrap().unwrap();

            lhs = if let Some(rule) = token.postfix_rule() {
                let Rule { lbp, .. } = rule;
                match token.kind {
                    TokenKind::LeftParen => {
                        // consume the op token
                        let _ = self.lexer.next();
                        self.call_expr(lhs)?
                    }
                    _ => unreachable!(),
                }
            } else if let Some(rule) = token.infix_rule() {
                let Rule { op, lbp, rbp } = rule;
                if lbp.unwrap() < min_bp {
                    break;
                }
                // consume the op token
                let _ = self.lexer.next();
                let rhs = self.expr_bp(rbp.unwrap())?;
                Expr::new_binary(lhs, op, rhs)
            } else {
                break;
            };
        }

        Ok(lhs)
    }

    // <call-expr> ::= IDENT "(" <args>? ")"
    fn call_expr(&mut self, ident: Expr) -> Result<Expr> {
        let ExprKind::Ident(callee) = ident.into_kind() else {
            return Err(
                self.syntax_error("expected a function name, found a non-identifier expression")
            );
        };
        let args = if self.consume_kind(TokenKind::RightParen)?.is_some() {
            vec![]
        } else {
            let args = self.args()?;
            self.expect(TokenKind::RightParen)?;
            args
        };
        Ok(Expr::new_call(callee, args))
    }

    // INT alternative of <primary>.
    fn integer(&mut self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Integer);
        // unwrap is OK because the lexer should only produce
        // lexemes containing valid i64 integer literals.
        token.lexeme.parse::<i64>().unwrap().into()
    }

    // BOOL alternative of <primary>.
    fn boolean(&mut self, token: Token) -> Expr {
        assert!(matches!(token.kind, TokenKind::True | TokenKind::False));
        (token.kind == TokenKind::True).into()
    }

    // IDENT alternative of <primary>.
    fn ident(&self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Ident);
        Expr::new_ident(token.lexeme)
    }

    // "(" <expr> ")" alternative of <primary>.
    fn group(&mut self, token: Token) -> Result<Expr> {
        let expr = self.expr_bp(0)?;
        self.expect(TokenKind::RightParen)?;
        Ok(expr)
    }

    // <args> ::= <expr> ("," <expr>)*
    fn args(&mut self) -> Result<Vec<Expr>> {
        let mut args = vec![self.expr()?];
        while self.consume_kind(TokenKind::Comma)?.is_some() {
            args.push(self.expr()?);
        }
        Ok(args)
    }

    fn line(&self) -> usize {
        self.lexer.line()
    }

    /// Returns the next token without advancing the underlying lexer.
    fn peek(&self) -> Option<Result<Token<'src>>> {
        // This simulates peeking by cloning the lexer and advancing the clone.
        // This preserves access to the underlying [`Lexer`], which would otherwise
        // be inaccessible if ownership were transferred to a [`Peekable`] wrapper.
        //
        // The drawback of this is we lose the benefit of caching and have to
        // clone the lexer on every peek. However, cloning this `Lexer` is cheap.
        // It copies some lightweight stack states without any heap allocation.
        self.lexer
            .clone()
            .next()
            .map(|result| result.map_err(Into::into))
    }

    /// Checks whether the next token satisfies `pred` without consuming it.
    /// Propagates lexer errors.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_if(&mut self, pred: impl FnOnce(&Token<'src>) -> bool) -> Result<bool> {
        let Some(token) = self.peek().transpose()? else {
            unreachable!()
        };
        Ok(pred(&token))
    }

    /// Checks whether the next token has the given kind without consuming it.
    /// Propagates lexer errors.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_kind(&mut self, kind: TokenKind) -> Result<bool> {
        self.check_if(|token| token.kind == kind)
    }

    /// Checks whether the next token is EOF.
    /// Propagates lexer errors.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_end(&mut self) -> Result<bool> {
        self.check_kind(TokenKind::EOF)
    }

    /// Consumes and returns the next token if it satisfies `pred`.
    ///
    /// # Return
    /// - `Ok(Some(token))` if the predicate matches. The token is consumed.
    /// - `Ok(None)` if the predicate doesn't match. The token stays in place.
    /// - `Err` with [`Error::UnexpectedEOF`] if the next token is EOF. EOF stays in place.
    /// - `Err` with the lexer error if lexing fails. Skips the invalid input.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn consume_if(
        &mut self,
        pred: impl FnOnce(&Token<'src>) -> bool,
    ) -> Result<Option<Token<'src>>> {
        let token = match self.peek().transpose() {
            Ok(Some(token)) => token,
            Ok(None) => unreachable!(),
            Err(error) => {
                let _ = self.lexer.next();
                return Err(error);
            }
        };
        if token.kind == TokenKind::EOF {
            return Err(self.eof_error());
        }
        if !pred(&token) {
            return Ok(None);
        }
        let token = self.lexer.next().transpose()?;
        Ok(token)
    }

    /// Consumes and returns the next token if it has the given kind.
    ///
    /// # Return
    /// - `Ok(Some(token))` if the kind matches. The token is consumed.
    /// - `Ok(None)` if the kind differs. The token stays in place.
    /// - `Err` with [`Error::UnexpectedEOF`] if the next token is EOF. EOF stays in place.
    /// - `Err` with the lexer error if lexing fails. Skips the invalid input.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn consume_kind(&mut self, kind: TokenKind) -> Result<Option<Token<'src>>> {
        self.consume_if(|token| token.kind == kind)
    }

    /// Requires the next token to have the given kind.
    ///
    /// # Return
    /// - `Ok(token)` if the kind matches. The token is consumed.
    /// - `Err` with [`Error::Syntax`] if the kind differs. The mismatched token is consumed.
    /// - `Err` if the lexer reports an error or yields an EOF token. The stream stays in place.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn expect(&mut self, kind: TokenKind) -> Result<Token<'src>> {
        if let Some(token) = self.consume_kind(kind)? {
            return Ok(token);
        }

        let error = self.syntax_error(format!("expected {kind}"));
        self.lexer.next();
        Err(error)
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
            rbp: Some(13),
        })
    }

    fn postfix_rule(&self) -> Option<Rule> {
        let op = match self.kind {
            TokenKind::LeftParen => Op::Call,
            _ => return None,
        };

        Some(Rule {
            op,
            lbp: Some(15),
            rbp: None,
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
    #[case::integer("42", Expr::new_integer(42))]
    #[case::true_literal("true", Expr::new_bool(true))]
    #[case::false_literal("false", Expr::new_bool(false))]
    #[case::ident("item", Expr::new_ident("item"))]
    #[case::grouped_integer("(42)", Expr::new_integer(42))]
    #[case::grouped_true("(true)", Expr::new_bool(true))]
    #[case::grouped_false("(false)", Expr::new_bool(false))]
    #[case::grouped_ident("(item)", Expr::new_ident("item"))]
    fn parses_primary_expr(#[case] source: &str, #[case] expected: Expr) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[rstest]
    #[case::negation("-a", Op::Neg)]
    #[case::logical_not("!a", Op::Not)]
    fn parses_unary_expr(#[case] source: &str, #[case] op: Op) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_unary(op, Expr::new_ident("a"));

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
    fn parses_binary_expr(#[case] source: &str, #[case] op: Op) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_binary(Expr::new_ident("a"), op, Expr::new_ident("b"));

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
    fn parses_binary_op_as_left_associative(#[case] source: &str, #[case] op: Op) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_binary(
            Expr::new_binary(Expr::new_ident("a"), op, Expr::new_ident("b")),
            op,
            Expr::new_ident("c"),
        );

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[rstest]
    #[case::and_over_or("a | b & c", Op::Or, Op::And)]
    #[case::equality_over_and("a & b == c", Op::And, Op::Eq)]
    #[case::comparison_over_equality("a == b < c", Op::Eq, Op::Lt)]
    #[case::addition_over_comparison("a < b + c", Op::Lt, Op::Add)]
    #[case::multiplication_over_addition("a + b * c", Op::Add, Op::Mul)]
    fn parses_binary_op_precedence(
        #[case] source: &str,
        #[case] outer_op: Op,
        #[case] inner_op: Op,
    ) {
        let mut parser = Parser::new(source);
        let expected = Expr::new_binary(
            Expr::new_ident("a"),
            outer_op,
            Expr::new_binary(Expr::new_ident("b"), inner_op, Expr::new_ident("c")),
        );

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[test]
    fn parses_composed_expr_with_grouping() {
        let mut parser = Parser::new("-a * (b + c) / d");
        let negated = Expr::new_unary(Op::Neg, Expr::new_ident("a"));
        let sum = Expr::new_binary(Expr::new_ident("b"), Op::Add, Expr::new_ident("c"));
        let product = Expr::new_binary(negated, Op::Mul, sum);
        let expected = Expr::new_binary(product, Op::Div, Expr::new_ident("d"));

        assert_eq!(parser.expr().unwrap(), expected);
    }

    #[test]
    fn reports_missing_closing_paren() {
        let mut parser = Parser::new("(42");
        let error = parser.expr().unwrap_err();

        assert_eq!(
            error.to_string(),
            "[line 1] UnexpectedEOF: unexpected end of input (in expression)",
        );
    }

    #[rstest]
    #[case::invalid_start("=", 1, "'='")]
    #[case::invalid_right_operand("1 +\n)", 2, "')'")]
    #[case::missing_unary_operand("!", 1, "end of input")]
    #[case::empty_input("", 1, "end of input")]
    fn reports_invalid_expr(#[case] source: &str, #[case] line: usize, #[case] found: &str) {
        let mut parser = Parser::new(source);
        let error = parser.expr().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!(
                "[line {line}] SyntaxError: expected an expression, found {found} (in expression)"
            )
        );
    }

    #[rstest]
    #[case::empty_blocks("if (ready) {} else {}", vec![], vec![])]
    #[case::non_empty_else(
        "if (ready) {} else { let x = 1; let y, z; }",
        vec![],
        vec![
            Stmt::new_let(vec!["x".to_owned()], Some(Expr::new_integer(1))),
            Stmt::new_let(vec!["y".to_owned(), "z".to_owned()], None),
        ],
    )]
    fn parses_if_stmt_with_else(
        #[case] source: &str,
        #[case] then_block: Block,
        #[case] else_block: Block,
    ) {
        let mut parser = Parser::new(source);
        let ident = Expr::new_ident("ready");
        let expected = Stmt::new_if(ident, then_block, Some(else_block));

        assert_eq!(parser.if_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::empty_block("if (ready) {}", vec![])]
    #[case::non_empty_block(
        "if (ready) { let x = 1; let y, z; }",
        vec![
            Stmt::new_let(vec!["x".to_owned()], Some(Expr::new_integer(1))),
            Stmt::new_let(vec!["y".to_owned(), "z".to_owned()], None),
        ],
    )]
    fn parses_if_stmt_without_else(#[case] source: &str, #[case] then_block: Block) {
        let mut parser = Parser::new(source);
        let ident = Expr::new_ident("ready");
        let expected = Stmt::new_if(ident, then_block, None);

        assert_eq!(parser.if_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::missing_opening_paren("if ready) {}", "SyntaxError: expected '('")]
    #[case::missing_closing_paren("if (ready {}", "SyntaxError: expected ')'")]
    #[case::missing_then_block("if (ready)", "UnexpectedEOF: unexpected end of input")]
    #[case::missing_else_block("if (ready) {} else", "UnexpectedEOF: unexpected end of input")]
    fn reports_malformed_if_stmt(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.if_stmt().unwrap_err();

        assert_eq!(error.to_string(), format!("[line 1] {message}"));
    }

    #[rstest]
    #[case::empty("{}", vec![], TokenKind::EOF)]
    #[case::non_empty(
        "{ let x = 1; return x; } let y;",
        vec![
            Stmt::new_let(vec!["x".to_owned()], Some(Expr::new_integer(1))),
            Stmt::new_return(Some(Expr::new_ident("x"))),
        ],
        TokenKind::Let,
    )]
    fn parses_block(#[case] source: &str, #[case] expected: Block, #[case] next: TokenKind) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.block_stmt().unwrap(), expected);
        assert!(parser.check_kind(next).unwrap());
    }

    #[rstest]
    #[case::missing_opening_brace("}", "SyntaxError: expected '{'")]
    #[case::missing_closing_brace("{", "UnexpectedEOF: unexpected end of input")]
    #[case::invalid_statement_start(
        "{ ; }",
        "SyntaxError: expected an expression, found ';' (in expression statement)"
    )]
    #[case::missing_operand(
        "{ 1 + ; }",
        "SyntaxError: expected an expression, found ';' (in expression statement)"
    )]
    #[case::missing_operand_at_eof(
        "{ 1 +",
        "SyntaxError: expected an expression, found end of input (in expression statement)"
    )]
    fn reports_malformed_block(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.block_stmt().unwrap_err();

        assert_eq!(error.to_string(), format!("[line 1] {message}"));
    }

    #[rstest]
    #[case::assignment(
        "x = x * 2;",
        Stmt::new_assign(
            "x".to_owned(),
            Expr::new_binary(Expr::new_ident("x"), Op::Mul, Expr::new_integer(2)),
        ),
    )]
    #[case::identifier("x;", Stmt::new_expr(Expr::new_ident("x")))]
    #[case::addition(
        "x + 1;",
        Stmt::new_expr(Expr::new_binary(Expr::new_ident("x"), Op::Add, Expr::new_integer(1),))
    )]
    #[case::equality(
        "x == 1;",
        Stmt::new_expr(Expr::new_binary(Expr::new_ident("x"), Op::Eq, Expr::new_integer(1),))
    )]
    fn parses_ident_led_item_stmt(#[case] source: &str, #[case] expected: Stmt) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.item_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::unexpected_integer(
        "x 1;",
        "SyntaxError: expected ';'",
        "assignment or expression statement"
    )]
    #[case::missing_assignment_semicolon(
        "x = 1",
        "UnexpectedEOF: unexpected end of input",
        "assignment or expression statement"
    )]
    #[case::invalid_assignment_target(
        "x + 1 = 2;",
        "SyntaxError: expected ';'",
        "assignment or expression statement"
    )]
    #[case::missing_variable_name("let ;", "SyntaxError: expected identifier", "'let' statement")]
    #[case::missing_if_paren("if true) {}", "SyntaxError: expected '('", "'if' statement")]
    #[case::missing_loop_body("loop }", "SyntaxError: expected '{'", "'loop' statement")]
    #[case::break_outside_loop(
        "break;",
        "SyntaxError: 'break' outside of a loop",
        "'break' statement"
    )]
    #[case::missing_return_semicolon(
        "return 1 }",
        "SyntaxError: expected ';'",
        "'return' statement"
    )]
    #[case::missing_expr_semicolon("1 }", "SyntaxError: expected ';'", "expression statement")]
    fn reports_invalid_item_stmt(
        #[case] source: &str,
        #[case] message: &str,
        #[case] context: &str,
    ) {
        let mut parser = Parser::new(source);
        let error = parser.item_stmt().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("[line 1] {message} (in {context})")
        );
    }

    #[rstest]
    #[case::one_name("let x;", Stmt::new_let(vec!["x".to_owned()], None))]
    #[case::with_initializer(
        "let x = 1;",
        Stmt::new_let(
            vec!["x".to_owned()],
            Some(Expr::new_integer(1)),
        ),
    )]
    #[case::multiple_names(
        "let a, b, c;",
        Stmt::new_let(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()], None),
    )]
    fn parses_let_stmt(#[case] source: &str, #[case] expected: Stmt) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.let_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::missing_name("let = 1;")]
    #[case::missing_name_after_comma("let a, ;")]
    #[case::missing_semicolon_after_initializer("let a = 1")]
    #[case::missing_semicolon_after_name_list("let a, b")]
    #[case::initializer_after_multiple_names("let a, b = 1;")]
    #[case::unexpected_token_after_name("let a 1;")]
    fn reports_invalid_let_stmt(#[case] source: &str) {
        let mut parser = Parser::new(source);

        assert!(parser.let_stmt().is_err());
    }

    #[rstest]
    #[case::empty_body("loop {}", vec![])]
    #[case::non_empty_body("loop { true; }", vec![Stmt::new_expr(Expr::new_bool(true))])]
    #[case::break_in_if(
        "loop { if (true) { break; } }",
        vec![Stmt::new_if(Expr::new_bool(true), vec![Stmt::new_break()], None)],
    )]
    #[case::nested_loops(
        "loop { loop { break; } break; }",
        vec![Stmt::new_loop(vec![Stmt::new_break()]), Stmt::new_break()],
    )]
    fn parses_loop_stmt(#[case] source: &str, #[case] body: Block) {
        let source = format!("{source} let x;");
        let mut parser = Parser::new(&source);

        assert_eq!(parser.loop_stmt().unwrap(), Stmt::new_loop(body));
        assert!(parser.check_kind(TokenKind::Let).unwrap());
    }

    #[rstest]
    #[case::missing_opening_brace("loop }", "SyntaxError: expected '{'")]
    #[case::missing_closing_brace("loop {", "UnexpectedEOF: unexpected end of input")]
    fn reports_malformed_loop_stmt(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.loop_stmt().unwrap_err();

        assert_eq!(error.to_string(), format!("[line 1] {message}"));
    }

    #[test]
    fn reports_missing_break_semicolon() {
        let mut parser = Parser::new("loop { break }");
        let error = parser.item_stmt().unwrap_err();

        assert_eq!(
            error.to_string(),
            "[line 1] SyntaxError: expected ';' (in 'loop' statement)"
        );
    }

    #[rstest]
    #[case::without_value("return;", Stmt::new_return(None))]
    #[case::with_value("return 42;", Stmt::new_return(Some(Expr::new_integer(42))))]
    fn parses_return_stmt(#[case] source: &str, #[case] expected: Stmt) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.return_stmt().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::without_value("return")]
    #[case::with_value("return 42")]
    fn reports_missing_return_semicolon(#[case] source: &str) {
        let mut parser = Parser::new(source);
        let error = parser.return_stmt().unwrap_err();

        assert_eq!(
            error.to_string(),
            "[line 1] UnexpectedEOF: unexpected end of input"
        );
    }

    #[test]
    fn parses_expr_stmt() {
        let mut parser = Parser::new("1 + 2; }");
        let expr = Expr::new_binary(Expr::new_integer(1), Op::Add, Expr::new_integer(2));

        assert_eq!(parser.expr_stmt().unwrap(), Stmt::new_expr(expr));
        assert!(parser.check_kind(TokenKind::RightBrace).unwrap());
    }

    #[rstest]
    #[case::end_of_input("1 + 2", "UnexpectedEOF: unexpected end of input")]
    #[case::before_closing_brace("1 + 2 }", "SyntaxError: expected ';'")]
    fn reports_missing_expr_stmt_semicolon(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.expr_stmt().unwrap_err();

        assert_eq!(error.to_string(), format!("[line 1] {message}"));
    }

    #[rstest]
    #[case::no_params("fun f() {}", &[], vec![])]
    #[case::one_param("fun f(a) {}", &["a"], vec![])]
    #[case::multiple_params("fun f(a, b) {}", &["a", "b"], vec![])]
    #[case::multiple_params_with_body(
        "fun f(a, b) { return b; }",
        &["a", "b"],
        vec![Stmt::new_return(Some(Expr::new_ident("b")))],
    )]
    fn parses_fun_stmt(#[case] source: &str, #[case] params: &[&str], #[case] body: Block) {
        let mut parser = Parser::new(source);
        let params = params.iter().map(|n| (*n).to_owned()).collect();

        assert_eq!(
            parser.fun_stmt().unwrap(),
            Stmt::new_fun("f".to_owned(), params, body)
        );
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::missing_name("fun () {}")]
    #[case::missing_opening_paren("fun f) {}")]
    #[case::invalid_param("fun f(1) {}")]
    #[case::trailing_comma("fun f(a,) {}")]
    #[case::missing_closing_paren("fun f(a {}")]
    #[case::wrong_closing_paren("fun f(a; {}")]
    #[case::missing_body("fun f()")]
    fn reports_invalid_fun_stmt(#[case] source: &str) {
        let mut parser = Parser::new(source);
        // let res = parser.fun_stmt().unwrap_err();
        // println!("{res}");
        assert!(parser.fun_stmt().is_err());
    }

    #[rstest]
    #[case::one_param("a) {", &["a"])]
    #[case::multiple_params("a, b, c) {", &["a", "b", "c"])]
    fn parses_params(#[case] source: &str, #[case] expected: &[&str]) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.params().unwrap(), expected);
        assert!(parser.check_kind(TokenKind::LeftBrace).unwrap());
    }

    #[rstest]
    #[case::missing_first_param(")")]
    #[case::invalid_param("1)")]
    #[case::missing_param_after_comma("a,)")]
    #[case::missing_comma("a b)")]
    #[case::wrong_closing_paren("a {")]
    fn reports_invalid_params(#[case] source: &str) {
        let mut parser = Parser::new(source);

        assert!(parser.params().is_err());
    }

    #[rstest]
    #[case::one_arg("42)", vec![Expr::new_integer(42)])]
    #[case::multiple_args(
        "1 + 2, true)",
        vec![
            Expr::new_binary(Expr::new_integer(1), Op::Add, Expr::new_integer(2)),
            Expr::new_bool(true),
        ],
    )]
    fn parses_args(#[case] source: &str, #[case] expected: Vec<Expr>) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.args().unwrap(), expected);
        assert!(parser.check_kind(TokenKind::RightParen).unwrap());
    }

    #[rstest]
    #[case::missing_first_arg(")")]
    #[case::missing_arg_after_comma("1,)")]
    fn reports_invalid_args(#[case] source: &str) {
        let mut parser = Parser::new(source);

        assert!(parser.args().is_err());
    }

    #[rstest]
    #[case::no_args("f()", vec![])]
    #[case::one_arg("f(42)", vec![Expr::new_integer(42)])]
    #[case::multiple_args("f(42, true)", vec![Expr::new_integer(42), Expr::new_bool(true)])]
    #[case::nested_call(
        "f(g(42))",
        vec![Expr::new_call("g".to_owned(), vec![Expr::new_integer(42)])],
    )]
    fn parses_call_expr(#[case] source: &str, #[case] args: Vec<Expr>) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.expr().unwrap(), Expr::new_call("f".to_owned(), args));
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::arithmetic("-f(42) + 1", Op::Neg, Op::Add, Expr::new_integer(1))]
    #[case::boolean("!f(42) & true", Op::Not, Op::And, Expr::new_bool(true))]
    fn call_expr_binds_tighter_than_unary_and_binary_ops(
        #[case] source: &str,
        #[case] unary: Op,
        #[case] binary: Op,
        #[case] rhs: Expr,
    ) {
        let mut parser = Parser::new(source);
        let call = Expr::new_call("f".to_owned(), vec![Expr::new_integer(42)]);
        let expected = Expr::new_binary(Expr::new_unary(unary, call), binary, rhs);

        assert_eq!(parser.expr().unwrap(), expected);
        assert!(parser.check_end().unwrap());
    }

    #[rstest]
    #[case::non_identifier_callee(
        "42(1)",
        "expected a function name, found a non-identifier expression"
    )]
    #[case::trailing_comma("f(42,)", "expected an expression, found ')'")]
    #[case::missing_closing_paren("f(42;", "expected ')'")]
    fn reports_invalid_call_expr(#[case] source: &str, #[case] message: &str) {
        let mut parser = Parser::new(source);
        let error = parser.expr().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("[line 1] SyntaxError: {message} (in expression)")
        );
    }

    #[rstest]
    #[case::matches("foo", true)]
    #[case::differs("bar", false)]
    fn check_if_leaves_the_token_in_place(#[case] lexeme: &str, #[case] expected: bool) {
        let mut parser = Parser::new("foo");

        assert_eq!(
            parser.check_if(|token| token.lexeme == lexeme).unwrap(),
            expected
        );
        assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, "foo");
    }

    #[rstest]
    #[case::matches(TokenKind::Let, true)]
    #[case::differs(TokenKind::Fun, false)]
    fn check_kind_leaves_the_token_in_place(#[case] kind: TokenKind, #[case] expected: bool) {
        let mut parser = Parser::new("let");

        assert_eq!(parser.check_kind(kind).unwrap(), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
    }

    #[rstest]
    #[case::before_eof("let", false, TokenKind::Let)]
    #[case::at_eof("", true, TokenKind::EOF)]
    fn check_end_leaves_the_token_in_place(
        #[case] source: &str,
        #[case] expected: bool,
        #[case] next: TokenKind,
    ) {
        let mut parser = Parser::new(source);

        assert_eq!(parser.check_end().unwrap(), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().kind, next);
    }

    #[rstest]
    #[case::matches("foo", Some("foo"), "bar")]
    #[case::differs("bar", None, "foo")]
    fn consume_if_advances_on_a_match(
        #[case] lexeme: &str,
        #[case] expected: Option<&str>,
        #[case] next: &str,
    ) {
        let mut parser = Parser::new("foo bar");

        let token = parser.consume_if(|token| token.lexeme == lexeme).unwrap();
        assert_eq!(token.map(|token| token.lexeme), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, next);
    }

    #[rstest]
    #[case::matches(TokenKind::Let, Some(TokenKind::Let), TokenKind::Fun)]
    #[case::differs(TokenKind::Fun, None, TokenKind::Let)]
    fn consume_kind_advances_on_a_match(
        #[case] kind: TokenKind,
        #[case] expected: Option<TokenKind>,
        #[case] next: TokenKind,
    ) {
        let mut parser = Parser::new("let fun");

        let token = parser.consume_kind(kind).unwrap();
        assert_eq!(token.map(|token| token.kind), expected);
        assert_eq!(parser.lexer.next().unwrap().unwrap().kind, next);
    }

    #[rstest]
    #[case::matches(TokenKind::Let, Ok(Token::new("let", TokenKind::Let, 2)))]
    #[case::differs(TokenKind::Fun, Err("[line 1] SyntaxError: expected 'fun'"))]
    fn expect_advances_on_a_match_or_mismatch(
        #[case] kind: TokenKind,
        #[case] expected: std::result::Result<Token<'static>, &str>,
    ) {
        let mut parser = Parser::new("\nlet fun");

        let result = parser.expect(kind).map_err(|error| error.to_string());
        assert_eq!(result, expected.map_err(str::to_owned));
        assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Fun);
    }

    #[test]
    fn consume_helpers_and_expect_leave_eof_in_place() {
        let mut parser = Parser::new("");
        let errors = [
            parser.consume_if(|_| true).unwrap_err(),
            parser.consume_kind(TokenKind::EOF).unwrap_err(),
            parser.expect(TokenKind::Let).unwrap_err(),
        ];

        for error in errors {
            assert!(matches!(error.error, Error::UnexpectedEOF));
        }
        assert_eq!(parser.lexer.next().unwrap().unwrap(), Token::new_eof(1));
    }

    #[test]
    #[should_panic(expected = "entered unreachable code")]
    fn check_if_panics_after_eof_is_consumed() {
        let mut parser = Parser::new("");
        parser.lexer.next();
        let _ = parser.check_if(|_| true);
    }

    #[test]
    #[should_panic(expected = "entered unreachable code")]
    fn consume_if_panics_after_eof_is_consumed() {
        let mut parser = Parser::new("");
        parser.lexer.next();
        let _ = parser.consume_if(|_| true);
    }
}
