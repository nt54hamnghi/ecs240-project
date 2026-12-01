use std::iter::Peekable;

use crate::ast::expr::{self, Expr};
use crate::ast::stmt::Stmt;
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

    fn stmt(&mut self) -> color_eyre::Result<Stmt> {
        todo!()
    }

    fn expr(&mut self) -> color_eyre::Result<Expr> {
        self.expr_bp(0)
    }

    fn expr_bp(&mut self, min_bp: usize) -> color_eyre::Result<Expr> {
        // `unwrap` is OK here as the lexer always yields an EOF token before returning `None`.
        // Reaching `None` here indicates a bug in the parser, which should stop at EOF.
        let token = self.lexer.next().unwrap()?;

        let lhs = match token.kind {
            TokenKind::EOF => todo!(),
            TokenKind::Integer => self.integer(token),
            TokenKind::True | TokenKind::False => self.boolean(token),
            TokenKind::Ident => self.ident(token),
            TokenKind::LeftParen => self.group(token)?,
            TokenKind::Minus => todo!(),
            _ => unreachable!("invalid expression token '{}'", token.lexeme),
        };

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
        self.expect(TokenKind::RightParen, token.line)
            .map_err(|_| {
                Error::custom(
                    "MissingClosingParen",
                    "expected ')' to close the parenthesized expression",
                )
            })?;
        Ok(expr)
    }

    fn expect(&mut self, kind: TokenKind, line: usize) -> color_eyre::Result<()> {
        if self.at_end()? {
            return Err(Error::UnexpectedEOF.at_line(line).into());
        }
        // `unwrap` is OK here because the lexer has not been exhausted.
        let token = self.lexer.peek().unwrap().as_ref().unwrap();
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

    fn at_end(&mut self) -> color_eyre::Result<bool> {
        let Some(token) = self.lexer.peek() else {
            return Ok(true);
        };
        match token.as_ref() {
            Ok(t) => Ok(t.kind == TokenKind::EOF),
            Err(e) => Err(e.clone().into()),
        }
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
}
