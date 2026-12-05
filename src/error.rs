use std::error::Error;
use std::fmt::{self, Display};

pub trait KindContext {
    fn kind(&self) -> &'static str;
}

#[derive(Debug, thiserror::Error)]
pub struct Located<E: Error + KindContext> {
    #[source]
    pub error: E,
    context: Option<String>,
    line: usize,
    site: Option<String>,
}

impl<E: Error + KindContext + Clone> Clone for Located<E> {
    fn clone(&self) -> Self {
        Self {
            error: self.error.clone(),
            context: self.context.clone(),
            line: self.line,
            site: self.site.clone(),
        }
    }
}

impl<E: Error + KindContext> Located<E> {
    pub fn line(&self) -> usize {
        self.line
    }

    pub fn site(&self) -> Option<&str> {
        self.site.as_deref()
    }

    /// Sets the site to the given lexeme.
    pub fn at(mut self, lexeme: impl Into<String>) -> Self {
        self.site = Some(lexeme.into());
        self
    }

    /// Sets the extra display text and returns the updated error.
    pub fn with(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Transforms the inner error while preserving its line and site.
    pub fn map_error<F>(self, map: impl FnOnce(E) -> F) -> Located<F>
    where
        F: Error + KindContext,
    {
        Located {
            error: map(self.error),
            context: self.context,
            line: self.line,
            site: self.site,
        }
    }
}

impl<E: Error + KindContext> Display for Located<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Located {
            error,
            context: extra,
            line,
            site,
        } = self;
        let kind = error.kind();
        write!(f, "[line {line}] {kind}: {error}")?;
        if let Some(lexeme) = site {
            write!(f, " at '{lexeme}'")?;
        }
        if let Some(extra) = extra {
            write!(f, " ({extra})")?;
        }
        Ok(())
    }
}

pub trait LocationContext: KindContext {
    fn on(self, line: usize) -> Located<Self>
    where
        Self: Error + Sized,
    {
        Located {
            error: self,
            context: None,
            line,
            site: None,
        }
    }
}

impl<E: KindContext + Error> LocationContext for E {}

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
        let error = ExpectedExpression.on(2).at(")");

        assert_eq!(error.site(), Some(")"));
        assert_eq!(
            error.to_string(),
            "[line 2] ExpectedExpression: expected expression at ')'"
        );
    }

    #[test]
    fn reports_line_only_site() {
        let error = ExpectedExpression.on(2);

        assert_eq!(error.site(), None);
        assert_eq!(
            error.to_string(),
            "[line 2] ExpectedExpression: expected expression"
        );
    }
}
