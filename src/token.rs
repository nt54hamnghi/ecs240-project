use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token<'src> {
    pub lexeme: &'src str,
    pub kind: TokenKind,
    pub line: usize,
}

impl<'src> Token<'src> {
    /// Create a token with its source lexeme, kind, and one-based line number.
    ///
    /// # Panics
    ///
    /// Panics if `line` is 0.
    pub const fn new(lexeme: &'src str, kind: TokenKind, line: usize) -> Self {
        assert!(line > 0, "line numbers start at 1");
        Self { lexeme, kind, line }
    }

    pub const fn new_eof(line: usize) -> Self {
        Token::new("", TokenKind::EOF, line)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    // Punctuation.
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    Comma,
    Semicolon,

    // Arithmetic operators.
    Plus,
    Minus,
    Star,
    Slash,

    // Boolean operators: !, &, and |.
    Bang,
    Ampersand,
    Pipe,

    // Assignment and comparison operators.
    Equal,
    EqualEqual,
    BangEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,

    // Keywords.
    Let,
    If,
    Else,
    Loop,
    Break,
    Fun,
    Return,

    // Identifiers and literals
    /// An identifier (`IDENT`).
    Ident,
    Integer,
    Character,
    True,
    False,

    /// End of input.
    #[allow(clippy::upper_case_acronyms)]
    EOF,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::LeftParen => "'('",
            Self::RightParen => "')'",
            Self::LeftBrace => "'{'",
            Self::RightBrace => "'}'",
            Self::Comma => "','",
            Self::Semicolon => "';'",
            Self::Plus => "'+'",
            Self::Minus => "'-'",
            Self::Star => "'*'",
            Self::Slash => "'/'",
            Self::Bang => "'!'",
            Self::Ampersand => "'&'",
            Self::Pipe => "'|'",
            Self::Equal => "'='",
            Self::EqualEqual => "'=='",
            Self::BangEqual => "'!='",
            Self::Greater => "'>'",
            Self::GreaterEqual => "'>='",
            Self::Less => "'<'",
            Self::LessEqual => "'<='",
            Self::Let => "'let'",
            Self::If => "'if'",
            Self::Else => "'else'",
            Self::Loop => "'loop'",
            Self::Break => "'break'",
            Self::Fun => "'fun'",
            Self::Return => "'return'",
            Self::Ident => "identifier",
            Self::Integer => "integer",
            Self::True => "'true'",
            Self::False => "'false'",
            Self::Character => "character",
            Self::EOF => "end of input",
        };
        f.pad(label)
    }
}
