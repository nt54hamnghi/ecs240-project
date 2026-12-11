use std::cmp::Ordering;
use std::error::Error;
use std::fmt::{self, Display};
use std::ops::Deref;

use color_eyre::Section;
use color_eyre::eyre::eyre;

pub trait KindContext {
    fn kind(&self) -> &'static str;
}

#[derive(Debug, thiserror::Error)]
pub struct Located<E> {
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

    /// Transforms the inner error while preserving its line and site.
    pub fn into_inner(self) -> E {
        self.error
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

#[derive(Debug)]
pub struct ErrorGroup<E>(Vec<E>);

impl<E> ErrorGroup<E> {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn push(&mut self, error: E) {
        self.0.push(error);
    }

    pub fn merge(&mut self, other: Self) {
        self.extend(other.0);
    }

    pub(crate) fn sort_by(&mut self, compare: impl FnMut(&E, &E) -> Ordering) {
        self.0.sort_by(compare);
    }
}

impl<E> Deref for ErrorGroup<E> {
    type Target = [E];

    fn deref(&self) -> &Self::Target {
        self.0.as_slice()
    }
}

impl<E> Extend<E> for ErrorGroup<E> {
    fn extend<T: IntoIterator<Item = E>>(&mut self, errors: T) {
        self.0.extend(errors);
    }
}

impl<E> From<E> for ErrorGroup<E> {
    fn from(err: E) -> Self {
        ErrorGroup(vec![err])
    }
}

impl<E: Error> From<ErrorGroup<E>> for color_eyre::Report {
    fn from(value: ErrorGroup<E>) -> Self {
        let count = value.0.len();
        let noun = if count == 1 { "error" } else { "errors" };

        value
            .0
            .into_iter()
            .fold(eyre!("{count} {noun}"), |report, error| {
                report.section(error.to_string())
            })
    }
}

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
