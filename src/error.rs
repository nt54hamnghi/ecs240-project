use std::error::Error;
use std::fmt::{self, Display};

pub trait KindContext {
    fn kind(&self) -> &'static str;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Site {
    Lexeme(String),
    End,
    None,
}
#[derive(Debug, thiserror::Error)]
pub struct Located<E: Error + KindContext> {
    #[source]
    pub error: E,
    line: usize,
    site: Site,
}

impl<E: Error + KindContext + Clone> Clone for Located<E> {
    fn clone(&self) -> Self {
        Self {
            error: self.error.clone(),
            line: self.line,
            site: self.site.clone(),
        }
    }
}

impl<E: Error + KindContext> Located<E> {
    pub fn line(&self) -> usize {
        self.line
    }

    pub fn site(&self) -> &Site {
        &self.site
    }

    /// Transforms the inner error while preserving its line and site.
    pub fn map_error<F>(self, map: impl FnOnce(E) -> F) -> Located<F>
    where
        F: Error + KindContext,
    {
        Located {
            error: map(self.error),
            line: self.line,
            site: self.site,
        }
    }
}

impl<E: Error + KindContext> Display for Located<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Located { error, line, site } = self;
        let kind = error.kind();
        write!(f, "[line {line}] {kind}: {error}")?;
        match site {
            Site::Lexeme(lexeme) => write!(f, " at '{lexeme}'"),
            Site::End => f.write_str(" at end"),
            Site::None => Ok(()),
        }
    }
}

pub trait AlphaContext: KindContext {
    fn at(self, line: usize, lexeme: impl Into<String>) -> Located<Self>
    where
        Self: Error + Sized,
    {
        Located {
            error: self,
            line,
            site: Site::Lexeme(lexeme.into()),
        }
    }

    fn at_end(self, line: usize) -> Located<Self>
    where
        Self: Error + Sized,
    {
        Located {
            error: self,
            line,
            site: Site::End,
        }
    }

    fn at_line(self, line: usize) -> Located<Self>
    where
        Self: Error + Sized,
    {
        Located {
            error: self,
            line,
            site: Site::None,
        }
    }
}

impl<E: KindContext + Error> AlphaContext for E {}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, thiserror::Error)]
    #[error("expected expression")]
    struct ExpectedExpression;

    impl KindContext for ExpectedExpression {
        fn kind(&self) -> &'static str {
            "ExpectedExpression"
        }
    }

    #[test]
    fn reports_lexeme_site() {
        let error = ExpectedExpression.at(2, ")");

        assert_eq!(error.site(), &Site::Lexeme(")".to_owned()));
        assert_eq!(
            error.to_string(),
            "[line 2] ExpectedExpression: expected expression at ')'"
        );
    }

    #[test]
    fn reports_end_of_input_site() {
        let error = ExpectedExpression.at_end(2);

        assert_eq!(error.site(), &Site::End);
        assert_eq!(
            error.to_string(),
            "[line 2] ExpectedExpression: expected expression at end"
        );
    }

    #[test]
    fn reports_line_only_site() {
        let error = ExpectedExpression.at_line(2);

        assert_eq!(error.site(), &Site::None);
        assert_eq!(
            error.to_string(),
            "[line 2] ExpectedExpression: expected expression"
        );
    }
}
