use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::expr::{Expr, ExprKind, Op};
use crate::ast::stmt::Stmt;
use crate::ast::{Ast, NodeId};
use crate::error::{KindContext, Located, LocationContext};
use crate::lexer::{self, Lexer};
use crate::token::{Token, TokenKind};

pub fn parse(source: &str) -> color_eyre::Result<Ast> {
    Parser::new(source)
        .parse()
        .map_err(color_eyre::Report::from)
}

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

type ErrorGroup = crate::error::ErrorGroup<Located<Error>>;

// This parser uses Pratt parsing, following the approach described at:
// https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html
#[derive(Debug)]
struct Parser<'src> {
    lexer: Lexer<'src>,
    lines: HashMap<NodeId, usize>,
    in_loop: bool,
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
            lines: HashMap::new(),
            in_loop: false,
        }
    }

    pub fn parse(mut self) -> Result<Ast, ErrorGroup> {
        let stmts = self.prog()?;
        Ok(Ast::new(stmts, self.lines))
    }

    fn record_stmt(&mut self, stmt: Stmt, line: usize) -> Stmt {
        self.lines.insert(stmt.id(), line);
        stmt
    }

    fn record_expr(&mut self, expr: Expr, line: usize) -> Expr {
        self.lines.insert(expr.id(), line);
        expr
    }

    // <prog> ::= <stmt>*
    fn prog(&mut self) -> Result<Vec<Rc<Stmt>>, ErrorGroup> {
        let mut prog = Vec::new();
        let mut errors = ErrorGroup::new();

        loop {
            match self.check_end() {
                Ok(true) => break,
                Ok(false) => match self.stmt() {
                    Ok(stmt) => prog.push(Rc::new(stmt)),
                    Err(grp) => {
                        errors.merge(grp);
                        errors.merge(self.sync_top_level());
                    }
                },
                Err(err) => errors.push(err),
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(prog)
    }

    fn sync_top_level(&mut self) -> ErrorGroup {
        let mut errors = ErrorGroup::new();
        let mut brace_depth = 0;
        loop {
            match self.peek() {
                Ok(token) => {
                    match token.kind {
                        TokenKind::EOF => break,
                        TokenKind::Let | TokenKind::Fun if brace_depth == 0 => break,
                        TokenKind::LeftBrace => brace_depth += 1,
                        TokenKind::RightBrace if brace_depth > 0 => brace_depth -= 1,
                        _ => {}
                    }
                    self.lexer.next();
                }
                Err(err) => errors.push(err),
            }
        }
        errors
    }

    // <stmt> ::= <let-stmt> | <func-stmt>
    fn stmt(&mut self) -> Result<Stmt, ErrorGroup> {
        let token = self.peek()?;

        match token.kind {
            TokenKind::Fun => self.fun_stmt(),
            TokenKind::Let => self
                .let_stmt()
                .map_err(|err| err.with("in 'let' statement").into()),
            _ => {
                self.lexer.next();
                let error = self.syntax_error("only 'let' or 'fun' are allowed as top-level items");
                Err(error.into())
            }
        }
    }

    // <block-stmt> ::= "{" <item-stmt>* "}"
    pub fn block_stmt(&mut self) -> Result<Vec<Stmt>, ErrorGroup> {
        self.expect(TokenKind::LeftBrace)?;

        let mut stmts = Vec::new();
        let mut errors = ErrorGroup::new();

        loop {
            match self.check_any_kind(&[TokenKind::RightBrace, TokenKind::EOF]) {
                Ok(true) => break,
                Ok(false) => {}
                Err(error) => {
                    errors.push(error);
                    continue;
                }
            }

            match self.item_stmt() {
                Ok(item) => stmts.push(item),
                Err(grp) => {
                    errors.merge(grp);
                    errors.merge(self.sync_block());
                }
            }
        }

        if let Err(error) = self.expect(TokenKind::RightBrace) {
            errors.push(error);
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(stmts)
    }

    fn sync_block(&mut self) -> ErrorGroup {
        let mut errors = ErrorGroup::new();
        loop {
            match self.peek() {
                Ok(token) => match token.kind {
                    TokenKind::RightBrace
                    | TokenKind::Let
                    | TokenKind::If
                    | TokenKind::Loop
                    | TokenKind::Break
                    | TokenKind::Return
                    | TokenKind::EOF => break,
                    TokenKind::Semicolon => {
                        self.lexer.next();
                        break;
                    }
                    _ => {
                        self.lexer.next();
                    }
                },
                Err(err) => errors.push(err),
            }
        }
        errors
    }

    // <item-stmt> ::= <let-stmt> | <assign-stmt> | <if-stmt>
    //               | <loop-stmt> | <break-stmt> | <return-stmt>
    //               | <expr-stmt>
    pub fn item_stmt(&mut self) -> Result<Stmt, ErrorGroup> {
        let token = self.peek()?;

        let (result, context) = match token.kind {
            TokenKind::If => return self.if_stmt(),
            TokenKind::Loop => return self.loop_stmt(),
            TokenKind::Let => (self.let_stmt(), "in 'let' statement"),
            TokenKind::Break => (self.break_stmt(), "in 'break' statement"),
            TokenKind::Return => (self.return_stmt(), "in 'return' statement"),
            TokenKind::Ident => (self.assign_stmt(), "in assignment or expression statement"),
            _ => (self.expr_stmt(), "in expression statement"),
        };

        result.map_err(|err| err.with(context).into())
    }

    // <expr-stmt> ::= <expr> ";"
    pub fn expr_stmt(&mut self) -> Result<Stmt, Located<Error>> {
        let expr = self.expr()?;
        self.finish_expr_stmt(expr)
    }

    fn finish_expr_stmt(&mut self, expr: Expr) -> Result<Stmt, Located<Error>> {
        self.expect(TokenKind::Semicolon)?;
        let line = *self
            .lines
            .get(&expr.id())
            .expect("statement expression must have a recorded line");
        Ok(self.record_stmt(Stmt::new_expr(expr), line))
    }

    // <let-stmt> ::= "let" IDENT ("," IDENT)* ";"
    //              | "let" IDENT "=" <expr> ";"
    pub fn let_stmt(&mut self) -> Result<Stmt, Located<Error>> {
        let line = self.expect(TokenKind::Let)?.line;
        let name = self.name()?;

        let stmt = if self.consume_kind(TokenKind::Semicolon)?.is_some() {
            // let x;
            Stmt::new_let(vec![name], None)
        } else if self.consume_kind(TokenKind::Equal)?.is_some() {
            // let x = <expr>;
            let value = self.expr()?;
            self.expect(TokenKind::Semicolon)?;
            Stmt::new_let(vec![name], Some(value))
        } else if self.consume_kind(TokenKind::Comma)?.is_some() {
            // let x, y, z;
            let mut names = vec![name, self.name()?];
            while self.consume_kind(TokenKind::Comma)?.is_some() {
                names.push(self.name()?);
            }
            self.expect(TokenKind::Semicolon)?;
            Stmt::new_let(names, None)
        } else {
            let error = self.syntax_error("expected ';', '=', or ',' after the variable name");
            return Err(error);
        };

        Ok(self.record_stmt(stmt, line))
    }

    // <assign-stmt> ::= IDENT "=" <expr> ";"
    // Also handles <expr-stmt> when it starts with IDENT.
    pub fn assign_stmt(&mut self) -> Result<Stmt, Located<Error>> {
        let expr = self.expr()?;
        if !matches!(expr.kind(), ExprKind::Ident(_))
            || self.consume_kind(TokenKind::Equal)?.is_none()
        {
            return self.finish_expr_stmt(expr);
        }

        let line = self
            .lines
            .remove(&expr.id())
            .expect("assignment target must have a recorded line");
        let ExprKind::Ident(name) = expr.into_kind() else {
            unreachable!();
        };
        let value = self.expr()?;
        self.expect(TokenKind::Semicolon)?;
        Ok(self.record_stmt(Stmt::new_assign(name, value), line))
    }

    // IDENT
    fn name(&mut self) -> Result<String, Located<Error>> {
        let token = self.expect(TokenKind::Ident)?;
        Ok(token.lexeme.to_owned())
    }

    // <if-stmt> ::= "if" "(" <expr> ")" <block-stmt> ("else" <block-stmt>)?
    pub fn if_stmt(&mut self) -> Result<Stmt, ErrorGroup> {
        let (line, cond) = self
            .if_header()
            .map_err(|err| err.with("in 'if' statement"))?;

        let then = self.block_stmt();
        let elze = self
            .consume_kind(TokenKind::Else)?
            .map(|_| self.block_stmt())
            .transpose();

        match (then, elze) {
            (Ok(then), Ok(elze)) => {
                let stmt = Stmt::new_if(cond, then, elze);
                Ok(self.record_stmt(stmt, line))
            }
            (Ok(_), Err(err)) | (Err(err), Ok(_)) => Err(err),
            (Err(err1), Err(err2)) => {
                let mut errors = ErrorGroup::new();
                errors.merge(err1);
                errors.merge(err2);
                Err(errors)
            }
        }
    }

    fn if_header(&mut self) -> Result<(usize, Expr), Located<Error>> {
        let line = self.expect(TokenKind::If)?.line;
        self.expect(TokenKind::LeftParen)?;
        let cond = self.expr()?;
        self.expect(TokenKind::RightParen)?;
        Ok((line, cond))
    }

    // <loop-stmt> ::= "loop" <block-stmt>
    pub fn loop_stmt(&mut self) -> Result<Stmt, ErrorGroup> {
        let line = self
            .expect(TokenKind::Loop)
            .map_err(|err| err.with("in 'loop' statement"))?
            .line;
        let in_loop = self.in_loop;
        self.in_loop = true;
        let body = self.block_stmt();
        self.in_loop = in_loop;

        Ok(self.record_stmt(Stmt::new_loop(body?), line))
    }

    // <break-stmt> ::= "break" ";"
    pub fn break_stmt(&mut self) -> Result<Stmt, Located<Error>> {
        let line = self.expect(TokenKind::Break)?.line;
        if !self.in_loop {
            return Err(self.syntax_error("'break' outside of a loop"));
        }
        self.expect(TokenKind::Semicolon)?;

        Ok(self.record_stmt(Stmt::new_break(), line))
    }

    // <return-stmt> ::= "return" <expr>? ";"
    pub fn return_stmt(&mut self) -> Result<Stmt, Located<Error>> {
        let line = self.expect(TokenKind::Return)?.line;
        let value =
            if self.check_if(|t| !matches!(t.kind, TokenKind::Semicolon | TokenKind::EOF))? {
                Some(self.expr()?)
            } else {
                None
            };
        self.expect(TokenKind::Semicolon)?;

        Ok(self.record_stmt(Stmt::new_return(value), line))
    }

    // <func-stmt> ::= "fun" IDENT "(" <param>? ")" <block-stmt>
    pub fn fun_stmt(&mut self) -> Result<Stmt, ErrorGroup> {
        let ctx = "in function declaration";
        let (line, name) = self.fun_header().map_err(|err| err.with(ctx))?;
        let params = if self.consume_kind(TokenKind::RightParen)?.is_some() {
            vec![]
        } else {
            self.params().map_err(|err| err.with(ctx))?
        };
        let body = self.block_stmt()?;
        Ok(self.record_stmt(Stmt::new_fun(name, params, body), line))
    }

    fn fun_header(&mut self) -> Result<(usize, String), Located<Error>> {
        let line = self.expect(TokenKind::Fun)?.line;
        let name = self.name()?;
        self.expect(TokenKind::LeftParen)?;
        Ok((line, name))
    }

    // <param> ::= IDENT ("," IDENT)*
    pub fn params(&mut self) -> Result<Vec<String>, Located<Error>> {
        let mut idents = vec![self.name()?];
        while self.consume_kind(TokenKind::Comma)?.is_some() {
            idents.push(self.name()?);
        }
        self.expect(TokenKind::RightParen)?;
        Ok(idents)
    }

    // <expr> ::= <or>
    fn expr(&mut self) -> Result<Expr, Located<Error>> {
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
    fn expr_bp(&mut self, min_bp: usize) -> Result<Expr, Located<Error>> {
        let token = match self.consume_kind(TokenKind::EOF)? {
            Some(_) => return Err(self.eof_error()),
            None => self.lexer.next().unwrap().unwrap(),
        };

        let mut lhs = match token.kind {
            TokenKind::Integer => self.integer(token),
            TokenKind::Character => self.character(token),
            TokenKind::True | TokenKind::False => self.boolean(token),
            TokenKind::Ident => self.ident(token),
            TokenKind::LeftParen => self.group()?,
            TokenKind::Minus | TokenKind::Bang => {
                // `unwrap` is OK because the token is known to be `-` or `!`,
                // so it must have a prefix rule.
                let Rule { op, rbp, .. } = token.prefix_rule().unwrap();
                let expr = self.expr_bp(rbp.unwrap())?;
                self.record_expr(Expr::new_unary(op, expr), token.line)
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
            let token = self.peek()?;

            lhs = if let Some(_rule) = token.postfix_rule() {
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
                self.record_expr(Expr::new_binary(lhs, op, rhs), token.line)
            } else {
                break;
            };
        }

        Ok(lhs)
    }

    // <call-expr> ::= IDENT "(" <args>? ")"
    fn call_expr(&mut self, ident: Expr) -> Result<Expr, Located<Error>> {
        let id = ident.id();
        let ExprKind::Ident(callee) = ident.into_kind() else {
            return Err(
                self.syntax_error("expected a function name, found a non-identifier expression")
            );
        };
        let line = self
            .lines
            .remove(&id)
            .expect("call callee must have a recorded line");
        let args = if self.consume_kind(TokenKind::RightParen)?.is_some() {
            vec![]
        } else {
            let args = self.args()?;
            self.expect(TokenKind::RightParen)?;
            args
        };
        Ok(self.record_expr(Expr::new_call(callee, args), line))
    }

    // INT alternative of <primary>.
    fn integer(&mut self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Integer);
        // unwrap is OK because the lexer should only produce
        // lexemes containing valid i64 integer literals.
        let expr = token.lexeme.parse::<i64>().unwrap().into();
        self.record_expr(expr, token.line)
    }

    // BOOL alternative of <primary>.
    fn boolean(&mut self, token: Token) -> Expr {
        assert!(matches!(token.kind, TokenKind::True | TokenKind::False));
        let expr = (token.kind == TokenKind::True).into();
        self.record_expr(expr, token.line)
    }

    fn character(&mut self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Character);

        let value = token.lexeme.chars().nth(1).unwrap();

        Expr::new_character(value)
    }

    // IDENT alternative of <primary>.
    fn ident(&mut self, token: Token) -> Expr {
        assert_eq!(token.kind, TokenKind::Ident);
        self.record_expr(Expr::new_ident(token.lexeme), token.line)
    }

    // "(" <expr> ")" alternative of <primary>.
    fn group(&mut self) -> Result<Expr, Located<Error>> {
        let expr = self.expr_bp(0)?;
        self.expect(TokenKind::RightParen)?;
        Ok(expr)
    }

    // <args> ::= <expr> ("," <expr>)*
    fn args(&mut self) -> Result<Vec<Expr>, Located<Error>> {
        let mut args = vec![self.expr()?];
        while self.consume_kind(TokenKind::Comma)?.is_some() {
            args.push(self.expr()?);
        }
        Ok(args)
    }

    fn line(&self) -> usize {
        self.lexer.line()
    }

    /// Returns the next token, including EOF, without consuming it.
    /// If lexing fails, advances past the invalid input and returns the lexer error.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn peek(&mut self) -> Result<Token<'src>, Located<Error>> {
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
            .expect("lexer exhausted after EOF was consumed")
            .inspect_err(|_| {
                let _ = self.lexer.next();
            })
            .map_err(Into::into)
    }

    /// Checks whether the next token satisfies `pred` without consuming it.
    /// If lexing fails, advances past the invalid input and returns the lexer error.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_if(
        &mut self,
        pred: impl FnOnce(&Token<'src>) -> bool,
    ) -> Result<bool, Located<Error>> {
        let token = self.peek()?;
        Ok(pred(&token))
    }

    /// Checks whether the next token has the given kind without consuming it.
    /// If lexing fails, advances past the invalid input and returns the lexer error.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_kind(&mut self, kind: TokenKind) -> Result<bool, Located<Error>> {
        self.check_if(|token| token.kind == kind)
    }

    /// Checks whether the next token has any of the given kinds without consuming it.
    /// If lexing fails, advances past the invalid input and returns the lexer error.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_any_kind(&mut self, kinds: &[TokenKind]) -> Result<bool, Located<Error>> {
        self.check_if(|token| kinds.contains(&token.kind))
    }

    /// Checks whether the next token is EOF without consuming it.
    /// If lexing fails, advances past the invalid input and returns the lexer error.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn check_end(&mut self) -> Result<bool, Located<Error>> {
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
    ) -> Result<Option<Token<'src>>, Located<Error>> {
        let token = self.peek()?;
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
    fn consume_kind(&mut self, kind: TokenKind) -> Result<Option<Token<'src>>, Located<Error>> {
        self.consume_if(|token| token.kind == kind)
    }

    /// Requires the next token to have the given kind.
    ///
    /// # Return
    /// - `Ok(token)` if the kind matches. The token is consumed.
    /// - `Err` with [`Error::Syntax`] if the kind differs. The token stays in place.
    /// - `Err` with [`Error::UnexpectedEOF`] if the next token is EOF. EOF stays in place.
    /// - `Err` with the lexer error if lexing fails. Skips the invalid input.
    ///
    /// # Panics
    /// Panics if the token stream is exhausted.
    fn expect(&mut self, kind: TokenKind) -> Result<Token<'src>, Located<Error>> {
        self.consume_kind(kind)?
            .ok_or_else(|| self.syntax_error(format!("expected {kind}")))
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
    use rstest::rstest;

    use crate::ast::stmt::Block;

    mod lines {
        use super::*;
        use crate::ast::stmt::StmtKind;

        #[rstest]
        #[case::let_stmt("\nlet\nx;")]
        #[case::fun_stmt("\nfun\nf() {}")]
        fn stmt(#[case] source: &str) {
            let mut parser = Parser::new(source);
            let stmt = parser.stmt().unwrap();

            assert_eq!(parser.lines[&stmt.id()], 2);
        }

        #[test]
        fn break_stmt() {
            let mut parser = Parser::new("\nbreak\n;");
            parser.in_loop = true;
            let stmt = parser.break_stmt().unwrap();

            assert_eq!(parser.lines[&stmt.id()], 2);
        }

        #[rstest]
        #[case::if_stmt("\nif\n(true) {} else {}")]
        #[case::loop_stmt("\nloop\n{}")]
        #[case::return_stmt("\nreturn\n;")]
        fn item_stmt(#[case] source: &str) {
            let mut parser = Parser::new(source);
            let stmt = parser.item_stmt().unwrap();

            assert_eq!(parser.lines[&stmt.id()], 2);
        }

        #[rstest]
        #[case::unary("\n-\n1")]
        #[case::binary("1\n+\n2")]
        fn operators(#[case] source: &str) {
            let mut parser = Parser::new(source);
            let expr = parser.expr().unwrap();

            assert_eq!(parser.lines[&expr.id()], 2);
        }

        #[rstest]
        #[case::integer("\n42")]
        #[case::boolean("\ntrue")]
        fn literals(#[case] source: &str) {
            let mut parser = Parser::new(source);
            let expr = parser.expr().unwrap();

            assert_eq!(parser.lines[&expr.id()], 2);
        }

        #[test]
        fn ident() {
            let mut parser = Parser::new("\nx");
            let expr = parser.expr().unwrap();

            assert_eq!(parser.lines[&expr.id()], 2);
        }

        #[test]
        fn assign() {
            let mut parser = Parser::new("\nx\n= 1;");
            let stmt = parser.assign_stmt().unwrap();
            let StmtKind::Assign(assign) = stmt.kind() else {
                panic!("expected an assignment");
            };

            assert_eq!(
                parser.lines,
                HashMap::from([(stmt.id(), 2), (assign.value.id(), 3)])
            );
        }

        #[test]
        fn call() {
            let mut parser = Parser::new("\nf\n()");
            let expr = parser.expr().unwrap();

            assert_eq!(parser.lines, HashMap::from([(expr.id(), 2)]));
        }

        #[rstest]
        #[case::literal_led("1\n+ 2;")]
        #[case::identifier_led("x\n+ 2;")]
        fn expression_statement(#[case] source: &str) {
            let mut parser = Parser::new(source);
            let stmt = parser.item_stmt().unwrap();
            let StmtKind::Expr(expr_stmt) = stmt.kind() else {
                panic!("expected an expression statement");
            };

            assert_eq!(parser.lines[&stmt.id()], 2);
            assert_eq!(parser.lines[&expr_stmt.expr.id()], 2);
        }
    }

    mod expr {
        use super::*;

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
        #[case::invalid_start("\n=", 2, "'='")]
        #[case::invalid_right_operand("1 + )", 1, "')'")]
        #[case::missing_unary_operand("!)", 1, "')'")]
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
    }

    mod simple_stmt {
        use super::*;

        #[rstest]
        #[case::one_name("let x;", Stmt::new_let(vec!["x".to_owned()], None))]
        #[case::initializer(
            "let x = 1;",
            Stmt::new_let(vec!["x".to_owned()], Some(Expr::new_integer(1)))
        )]
        #[case::multiple_names(
            "let x, y, z;",
            Stmt::new_let(vec!["x".to_owned(), "y".to_owned(), "z".to_owned()], None)
        )]
        fn let_stmt(#[case] source: &str, #[case] expected: Stmt) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.let_stmt().unwrap(), expected);
            assert!(parser.check_end().unwrap());
        }

        #[rstest]
        #[case::missing_name("let = 1;", "SyntaxError: expected identifier")]
        #[case::missing_name_after_comma("let x, ;", "SyntaxError: expected identifier")]
        #[case::missing_terminator("let x = 1", "UnexpectedEOF: unexpected end of input")]
        #[case::missing_list_terminator("let x, y", "UnexpectedEOF: unexpected end of input")]
        #[case::list_initializer("let x, y = 1;", "SyntaxError: expected ';'")]
        #[case::unexpected_token(
            "let x 1;",
            "SyntaxError: expected ';', '=', or ',' after the variable name"
        )]
        fn let_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let error = parser.let_stmt().unwrap_err();

            assert_eq!(error.to_string(), format!("[line 1] {expected}"));
        }

        #[rstest]
        #[case::assign("x = 42;", Stmt::new_assign("x".to_owned(), Expr::new_integer(42)))]
        #[case::ident("x;", Stmt::new_expr(Expr::new_ident("x")))]
        #[case::call("f();", Stmt::new_expr(Expr::new_call("f".to_owned(), vec![])))]
        fn assign_stmt(#[case] source: &str, #[case] expected: Stmt) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.assign_stmt().unwrap(), expected);
            assert!(parser.check_end().unwrap());
        }

        #[rstest]
        #[case::missing_value(
            "x = ;",
            "SyntaxError: expected an expression, found ';' (in expression)"
        )]
        #[case::missing_terminator("x = 1 }", "SyntaxError: expected ';'")]
        #[case::invalid_target("x + 1 = 2;", "SyntaxError: expected ';'")]
        fn assign_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let error = parser.assign_stmt().unwrap_err();

            assert_eq!(error.to_string(), format!("[line 1] {expected}"));
        }

        #[test]
        fn expr_stmt() {
            let mut parser = Parser::new("1 + 2; }");
            let expr = Expr::new_binary(Expr::new_integer(1), Op::Add, Expr::new_integer(2));

            assert_eq!(parser.expr_stmt().unwrap(), Stmt::new_expr(expr));
            assert!(parser.check_kind(TokenKind::RightBrace).unwrap());
        }

        #[rstest]
        #[case::end_of_input("1 + 2", "UnexpectedEOF: unexpected end of input")]
        #[case::before_closing_brace("1 + 2 }", "SyntaxError: expected ';'")]
        fn expr_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let error = parser.expr_stmt().unwrap_err();

            assert_eq!(error.to_string(), format!("[line 1] {expected}"));
        }
    }

    mod control_flow {
        use super::*;

        #[rstest]
        #[case::no_else(
            "if (ready) { true; } }",
            vec![Stmt::new_expr(true.into())],
            None,
            TokenKind::RightBrace
        )]
        #[case::with_else(
            "if (ready) {} else { true; }",
            vec![],
            Some(vec![Stmt::new_expr(true.into())]),
            TokenKind::EOF
        )]
        fn if_stmt(
            #[case] source: &str,
            #[case] then_block: Block,
            #[case] else_block: Option<Block>,
            #[case] next: TokenKind,
        ) {
            let mut parser = Parser::new(source);
            let expected = Stmt::new_if(Expr::new_ident("ready"), then_block, else_block);

            assert_eq!(parser.if_stmt().unwrap(), expected);
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[rstest]
        #[case::missing_opening_paren(
            "if ready) {}",
            "SyntaxError: expected '(' (in 'if' statement)"
        )]
        #[case::missing_closing_paren(
            "if (ready {}",
            "SyntaxError: expected ')' (in 'if' statement)"
        )]
        #[case::missing_then_block("if (ready)", "UnexpectedEOF: unexpected end of input")]
        #[case::missing_else_block("if (ready) {} else", "UnexpectedEOF: unexpected end of input")]
        fn if_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let errors = parser.if_stmt().unwrap_err();

            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].to_string(), format!("[line 1] {expected}"));
        }

        #[test]
        fn if_branch_errors() {
            let mut parser = Parser::new("if (true) {\nlet = 1;\n} else {\nreturn 1 + ;\n}");
            let errors = parser.if_stmt().unwrap_err();
            let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();

            assert_eq!(
                messages,
                [
                    "[line 2] SyntaxError: expected identifier (in 'let' statement)",
                    "[line 4] SyntaxError: expected an expression, found ';' (in 'return' statement)",
                ]
            );
        }

        #[rstest]
        #[case::empty("loop {}", vec![])]
        #[case::expression("loop { true; }", vec![Stmt::new_expr(true.into())])]
        #[case::break_in_if(
            "loop { if (true) { break; } }",
            vec![Stmt::new_if(true.into(), vec![Stmt::new_break()], None)]
        )]
        #[case::nested(
            "loop { loop { break; } break; }",
            vec![Stmt::new_loop(vec![Stmt::new_break()]), Stmt::new_break()]
        )]
        fn loop_stmt(#[case] source: &str, #[case] body: Block) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.loop_stmt().unwrap(), Stmt::new_loop(body));
            assert!(parser.check_end().unwrap());
            assert!(!parser.in_loop);
        }

        #[rstest]
        #[case::missing_opening_brace("loop }", "SyntaxError: expected '{'")]
        #[case::missing_closing_brace("loop {", "UnexpectedEOF: unexpected end of input")]
        #[case::missing_break_terminator(
            "loop { break }",
            "SyntaxError: expected ';' (in 'break' statement)"
        )]
        fn loop_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let errors = parser.loop_stmt().unwrap_err();

            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].to_string(), format!("[line 1] {expected}"));
            assert!(!parser.in_loop);
        }

        #[test]
        fn break_stmt() {
            let mut parser = Parser::new("break;");
            parser.in_loop = true;

            assert_eq!(parser.break_stmt().unwrap(), Stmt::new_break());
            assert!(parser.check_end().unwrap());
        }

        #[rstest]
        #[case::outside_loop("break;", false, "SyntaxError: 'break' outside of a loop")]
        #[case::missing_terminator("break }", true, "SyntaxError: expected ';'")]
        #[case::end_of_input("break", true, "UnexpectedEOF: unexpected end of input")]
        fn break_error(#[case] source: &str, #[case] in_loop: bool, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            parser.in_loop = in_loop;
            let error = parser.break_stmt().unwrap_err();

            assert_eq!(error.to_string(), format!("[line 1] {expected}"));
        }

        #[rstest]
        #[case::without_value("return;", Stmt::new_return(None))]
        #[case::with_value("return 42;", Stmt::new_return(Some(Expr::new_integer(42))))]
        fn return_stmt(#[case] source: &str, #[case] expected: Stmt) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.return_stmt().unwrap(), expected);
            assert!(parser.check_end().unwrap());
        }

        #[rstest]
        #[case::without_value("return", "UnexpectedEOF: unexpected end of input")]
        #[case::with_value("return 42", "UnexpectedEOF: unexpected end of input")]
        #[case::before_closing_brace("return 42 }", "SyntaxError: expected ';'")]
        fn return_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let error = parser.return_stmt().unwrap_err();

            assert_eq!(error.to_string(), format!("[line 1] {expected}"));
        }
    }

    mod fun_decl {
        use super::*;

        #[rstest]
        #[case::no_params("fun f() {}", &[], vec![])]
        #[case::one_param("fun f(a) {}", &["a"], vec![])]
        #[case::multiple_params("fun f(a, b) {}", &["a", "b"], vec![])]
        #[case::with_body(
            "fun f(a, b) { return b; }",
            &["a", "b"],
            vec![Stmt::new_return(Some(Expr::new_ident("b")))]
        )]
        fn fun_stmt(#[case] source: &str, #[case] params: &[&str], #[case] body: Block) {
            let mut parser = Parser::new(source);
            let params = params.iter().map(|name| (*name).to_owned()).collect();
            let expected = Stmt::new_fun("f".to_owned(), params, body);

            assert_eq!(parser.fun_stmt().unwrap(), expected);
            assert!(parser.check_end().unwrap());
        }

        #[rstest]
        #[case::missing_name(
            "fun () {}",
            "SyntaxError: expected identifier (in function declaration)"
        )]
        #[case::missing_opening_paren(
            "fun f) {}",
            "SyntaxError: expected '(' (in function declaration)"
        )]
        #[case::invalid_param(
            "fun f(1) {}",
            "SyntaxError: expected identifier (in function declaration)"
        )]
        #[case::trailing_comma(
            "fun f(a,) {}",
            "SyntaxError: expected identifier (in function declaration)"
        )]
        #[case::missing_closing_paren(
            "fun f(a {}",
            "SyntaxError: expected ')' (in function declaration)"
        )]
        #[case::wrong_closing_paren(
            "fun f(a; {}",
            "SyntaxError: expected ')' (in function declaration)"
        )]
        #[case::missing_body("fun f()", "UnexpectedEOF: unexpected end of input")]
        #[case::invalid_body(
            "fun f() { let = 1; }",
            "SyntaxError: expected identifier (in 'let' statement)"
        )]
        fn fun_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let errors = parser.fun_stmt().unwrap_err();

            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].to_string(), format!("[line 1] {expected}"));
        }

        #[rstest]
        #[case::one("a) {", &["a"])]
        #[case::multiple("a, b, c) {", &["a", "b", "c"])]
        fn params(#[case] source: &str, #[case] expected: &[&str]) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.params().unwrap(), expected);
            assert_eq!(parser.peek().unwrap().kind, TokenKind::LeftBrace);
        }

        #[rstest]
        #[case::missing_first_param(")", "SyntaxError: expected identifier")]
        #[case::invalid_param("1)", "SyntaxError: expected identifier")]
        #[case::missing_param_after_comma("a,)", "SyntaxError: expected identifier")]
        #[case::missing_comma("a b)", "SyntaxError: expected ')'")]
        #[case::wrong_closing_paren("a {", "SyntaxError: expected ')'")]
        fn param_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let error = parser.params().unwrap_err();

            assert_eq!(error.to_string(), format!("[line 1] {expected}"));
        }
    }

    mod block_dispatch {
        use super::*;

        #[rstest]
        #[case::empty("{}", vec![], TokenKind::EOF)]
        #[case::multiple_items(
            "{ let x; x = 1; return x; } }",
            vec![
                Stmt::new_let(vec!["x".to_owned()], None),
                Stmt::new_assign("x".to_owned(), Expr::new_integer(1)),
                Stmt::new_return(Some(Expr::new_ident("x"))),
            ],
            TokenKind::RightBrace
        )]
        fn block_stmt(#[case] source: &str, #[case] expected: Block, #[case] next: TokenKind) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.block_stmt().unwrap(), expected);
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[rstest]
        #[case::missing_opening_brace("let x;", &["[line 1] SyntaxError: expected '{'"])]
        #[case::missing_closing_brace(
            "{ let = 1;",
            &[
                "[line 1] SyntaxError: expected identifier (in 'let' statement)",
                "[line 1] UnexpectedEOF: unexpected end of input",
            ]
        )]
        #[case::multiple_items(
            "{\nlet = 1;\nreturn 1 + ;\n}",
            &[
                "[line 2] SyntaxError: expected identifier (in 'let' statement)",
                "[line 3] SyntaxError: expected an expression, found ';' (in 'return' statement)",
            ]
        )]
        fn block_error(#[case] source: &str, #[case] expected: &[&str]) {
            let mut parser = Parser::new(source);
            let errors = parser.block_stmt().unwrap_err();
            let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();

            assert_eq!(messages, expected);
        }

        #[test]
        fn block_lexer_errors() {
            let mut parser = Parser::new("{ @# let = 1; } let x;");
            let errors = parser.block_stmt().unwrap_err();

            assert_eq!(errors.len(), 3);
            for (error, expected) in errors.iter().zip(['@', '#']) {
                assert!(matches!(
                    error.error,
                    Error::Lexing(lexer::Error::UnexpectedCharacter(found)) if found == expected
                ));
            }
            assert_eq!(
                errors[2].to_string(),
                "[line 1] SyntaxError: expected identifier (in 'let' statement)"
            );
            assert_eq!(parser.peek().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::declaration("let x;", Stmt::new_let(vec!["x".to_owned()], None))]
        #[case::conditional("if (true) {}", Stmt::new_if(Expr::new_bool(true), vec![], None))]
        #[case::loop_stmt("loop {}", Stmt::new_loop(vec![]))]
        #[case::return_stmt("return;", Stmt::new_return(None))]
        #[case::assignment("x = 42;", Stmt::new_assign("x".to_owned(), Expr::new_integer(42)))]
        #[case::identifier("x;", Stmt::new_expr(Expr::new_ident("x")))]
        #[case::call("f();", Stmt::new_expr(Expr::new_call("f".to_owned(), vec![])))]
        #[case::expression("42;", Stmt::new_expr(Expr::new_integer(42)))]
        fn item_stmt(#[case] source: &str, #[case] expected: Stmt) {
            let source = format!("{source} }}");
            let mut parser = Parser::new(&source);

            assert_eq!(parser.item_stmt().unwrap(), expected);
            assert_eq!(parser.peek().unwrap().kind, TokenKind::RightBrace);
        }

        #[rstest]
        #[case::declaration("let = 1;", "SyntaxError: expected identifier (in 'let' statement)")]
        #[case::break_stmt(
            "break;",
            "SyntaxError: 'break' outside of a loop (in 'break' statement)"
        )]
        #[case::assignment(
            "x = 1 }",
            "SyntaxError: expected ';' (in assignment or expression statement)"
        )]
        #[case::expression("42 }", "SyntaxError: expected ';' (in expression statement)")]
        #[case::loop_body("loop { break }", "SyntaxError: expected ';' (in 'break' statement)")]
        fn item_error(#[case] source: &str, #[case] expected: &str) {
            let mut parser = Parser::new(source);
            let errors = parser.item_stmt().unwrap_err();

            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].to_string(), format!("[line 1] {expected}"));
        }
    }

    mod recovery {
        use super::*;

        #[rstest]
        #[case::empty("", vec![])]
        #[case::declarations(
            "let x = 1; fun f() { return x; }",
            vec![
                Stmt::new_let(vec!["x".to_owned()], Some(Expr::new_integer(1))),
                Stmt::new_fun(
                    "f".to_owned(),
                    vec![],
                    vec![Stmt::new_return(Some(Expr::new_ident("x")))],
                ),
            ]
        )]
        fn prog(#[case] source: &str, #[case] expected: Vec<Stmt>) {
            let expected: Vec<_> = expected.into_iter().map(Rc::new).collect();
            let stmts = Parser::new(source).prog().unwrap();
            assert_eq!(stmts, expected);
        }

        #[rstest]
        #[case::statement_errors(
            "let x = 4\nfun main() {\nlet = 1;\nreturn 1 + ;\n}",
            &[
                "[line 1] SyntaxError: expected ';' (in 'let' statement)",
                "[line 3] SyntaxError: expected identifier (in 'let' statement)",
                "[line 4] SyntaxError: expected an expression, found ';' (in 'return' statement)",
            ]
        )]
        #[case::malformed_function_header(
            "fun f(a,) {\nloop { let = 1; }\nlet = 2;\n}\nlet = 3;",
            &[
                "[line 1] SyntaxError: expected identifier (in function declaration)",
                "[line 5] SyntaxError: expected identifier (in 'let' statement)",
            ]
        )]
        #[case::consecutive_lexer_errors(
            "@# let = 1;",
            &[
                "[line 1] UnexpectedCharacter: unrecognized input '@' at '@'",
                "[line 1] UnexpectedCharacter: unrecognized input '#' at '#'",
                "[line 1] SyntaxError: expected identifier (in 'let' statement)",
            ]
        )]
        fn prog_error(#[case] source: &str, #[case] expected: &[&str]) {
            let errors = Parser::new(source).prog().unwrap_err();
            let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();

            assert_eq!(messages, expected);
        }

        #[rstest]
        #[case::let_stmt("let x;", Stmt::new_let(vec!["x".to_owned()], None))]
        #[case::fun_stmt("fun f() {}", Stmt::new_fun("f".to_owned(), vec![], vec![]))]
        fn stmt(#[case] source: &str, #[case] expected: Stmt) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.stmt().unwrap(), expected);
            assert!(parser.check_end().unwrap());
        }

        #[rstest]
        #[case::non_declaration(
            "return;",
            "SyntaxError: only 'let' or 'fun' are allowed as top-level items",
            TokenKind::Semicolon
        )]
        #[case::invalid_let(
            "let = 1;",
            "SyntaxError: expected identifier (in 'let' statement)",
            TokenKind::Equal
        )]
        #[case::lexer_error(
            "@let x;",
            "UnexpectedCharacter: unrecognized input '@' at '@'",
            TokenKind::Let
        )]
        fn stmt_error(#[case] source: &str, #[case] expected: &str, #[case] next: TokenKind) {
            let mut parser = Parser::new(source);
            let errors = parser.stmt().unwrap_err();

            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].to_string(), format!("[line 1] {expected}"));
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[rstest]
        #[case::next_let("return 42; let x;", TokenKind::Let)]
        #[case::nested_braces("{ let x; { fun hidden() {} } } fun f() {}", TokenKind::Fun)]
        #[case::unmatched_closing_brace("} let x;", TokenKind::Let)]
        #[case::unclosed_body("{ let x;", TokenKind::EOF)]
        fn sync_top_level(#[case] source: &str, #[case] next: TokenKind) {
            let mut parser = Parser::new(source);

            assert!(parser.sync_top_level().is_empty());
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[test]
        fn sync_top_level_error() {
            let mut parser = Parser::new("@let x;");
            let errors = parser.sync_top_level();

            assert_eq!(errors.len(), 1);
            assert!(matches!(errors[0].error, Error::Lexing(_)));
            assert_eq!(parser.peek().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::semicolon("x = 1; y = 2;", TokenKind::Ident)]
        #[case::next_statement("x = 1 return;", TokenKind::Return)]
        #[case::closing_brace("x = 1 }", TokenKind::RightBrace)]
        #[case::end_of_input("x = 1", TokenKind::EOF)]
        fn sync_block(#[case] source: &str, #[case] next: TokenKind) {
            let mut parser = Parser::new(source);

            assert!(parser.sync_block().is_empty());
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[test]
        fn sync_block_error() {
            let mut parser = Parser::new("@return;");
            let errors = parser.sync_block();

            assert_eq!(errors.len(), 1);
            assert!(matches!(errors[0].error, Error::Lexing(_)));
            assert_eq!(parser.peek().unwrap().kind, TokenKind::Return);
        }
    }

    mod token_helpers {
        use super::*;

        #[rstest]
        #[case::token("let", Token::new("let", TokenKind::Let, 1))]
        #[case::eof("", Token::new_eof(1))]
        fn peek_token(#[case] source: &str, #[case] token: Token<'_>) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.peek().unwrap(), token);
            assert_eq!(parser.lexer.next().unwrap().unwrap(), token);
        }

        #[test]
        fn peek_errors() {
            let mut parser = Parser::new("@#let");

            for expected in ['@', '#'] {
                let error = parser.peek().unwrap_err();
                assert!(matches!(
                    error.error,
                    Error::Lexing(lexer::Error::UnexpectedCharacter(found)) if found == expected
                ));
            }
            assert_eq!(parser.peek().unwrap().kind, TokenKind::Let);
        }

        #[test]
        #[should_panic(expected = "lexer exhausted after EOF was consumed")]
        fn peek_exhausted() {
            let mut parser = Parser::new("");
            parser.lexer.next();

            let _ = parser.peek();
        }

        #[test]
        fn check_if_error() {
            let mut parser = Parser::new("@foo");

            let error = parser.check_if(|_| true).unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, "foo");
        }

        #[rstest]
        #[case::matches("foo", true)]
        #[case::differs("bar", false)]
        fn check_if(#[case] lexeme: &str, #[case] expected: bool) {
            let mut parser = Parser::new("foo");

            assert_eq!(
                parser.check_if(|token| token.lexeme == lexeme).unwrap(),
                expected
            );
            assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, "foo");
        }

        #[test]
        fn check_kind_error() {
            let mut parser = Parser::new("@let");

            let error = parser.check_kind(TokenKind::Let).unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::matches(TokenKind::Let, true)]
        #[case::differs(TokenKind::Fun, false)]
        fn check_kind(#[case] kind: TokenKind, #[case] expected: bool) {
            let mut parser = Parser::new("let");

            assert_eq!(parser.check_kind(kind).unwrap(), expected);
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[test]
        fn check_any_kind_error() {
            let mut parser = Parser::new("@let");

            let error = parser.check_any_kind(&[TokenKind::Let]).unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::matches(&[TokenKind::Fun, TokenKind::Let], true)]
        #[case::differs(&[TokenKind::Fun, TokenKind::If], false)]
        #[case::empty(&[], false)]
        fn check_any_kind(#[case] kinds: &[TokenKind], #[case] expected: bool) {
            let mut parser = Parser::new("let");

            assert_eq!(parser.check_any_kind(kinds).unwrap(), expected);
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[test]
        fn check_end_error() {
            let mut parser = Parser::new("@let");

            let error = parser.check_end().unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::token("let", false, TokenKind::Let)]
        #[case::eof("", true, TokenKind::EOF)]
        fn check_end(#[case] source: &str, #[case] expected: bool, #[case] next: TokenKind) {
            let mut parser = Parser::new(source);

            assert_eq!(parser.check_end().unwrap(), expected);
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, next);
        }

        #[test]
        fn consume_if_error() {
            let mut parser = Parser::new("@foo");

            let error = parser.consume_if(|_| true).unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().lexeme, "foo");
        }

        #[rstest]
        #[case::matches("foo", Some("foo"), "bar")]
        #[case::differs("bar", None, "foo")]
        fn consume_if(#[case] lexeme: &str, #[case] expected: Option<&str>, #[case] next: &str) {
            let mut parser = Parser::new("foo bar");

            let token = parser.consume_if(|token| token.lexeme == lexeme).unwrap();
            assert_eq!(token.map(|token| token.lexeme), expected);
            assert_eq!(parser.peek().unwrap().lexeme, next);
        }

        #[test]
        fn consume_kind_error() {
            let mut parser = Parser::new("@let");

            let error = parser.consume_kind(TokenKind::Let).unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::matches(TokenKind::Let, Some(TokenKind::Let), TokenKind::Fun)]
        #[case::differs(TokenKind::Fun, None, TokenKind::Let)]
        fn consume_kind(
            #[case] kind: TokenKind,
            #[case] expected: Option<TokenKind>,
            #[case] next: TokenKind,
        ) {
            let mut parser = Parser::new("let fun");

            let token = parser.consume_kind(kind).unwrap();
            assert_eq!(token.map(|token| token.kind), expected);
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[test]
        fn expect_error() {
            let mut parser = Parser::new("@let");

            let error = parser.expect(TokenKind::Let).unwrap_err();
            assert!(matches!(error.error, Error::Lexing(_)));
            assert_eq!(parser.lexer.next().unwrap().unwrap().kind, TokenKind::Let);
        }

        #[rstest]
        #[case::matches(TokenKind::Let, Ok(TokenKind::Let), TokenKind::Fun)]
        #[case::differs(
            TokenKind::Fun,
            Err("[line 1] SyntaxError: expected 'fun'"),
            TokenKind::Let
        )]
        fn expect_kind(
            #[case] kind: TokenKind,
            #[case] expected: Result<TokenKind, &str>,
            #[case] next: TokenKind,
        ) {
            let mut parser = Parser::new("let fun");

            let result = parser
                .expect(kind)
                .map(|token| token.kind)
                .map_err(|err| err.to_string());
            assert_eq!(result, expected.map_err(str::to_owned));
            assert_eq!(parser.peek().unwrap().kind, next);
        }

        #[test]
        fn consume_eof() {
            let mut parser = Parser::new("");
            let errors = [
                parser.consume_if(|_| true).unwrap_err(),
                parser.consume_kind(TokenKind::EOF).unwrap_err(),
                parser.expect(TokenKind::EOF).unwrap_err(),
            ];

            for error in errors {
                assert!(matches!(error.error, Error::UnexpectedEOF));
            }
            assert_eq!(parser.peek().unwrap(), Token::new_eof(1));
            assert_eq!(parser.lexer.next().unwrap().unwrap(), Token::new_eof(1));
        }
    }
}
