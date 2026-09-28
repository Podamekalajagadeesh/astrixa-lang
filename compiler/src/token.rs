#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Fn,
    Let,
    Return,
    If,
    Else,
    While,
    Panic,
    Try,
    Catch,
    Match,
    FatArrow,
    Import,
    Export,
    True,
    False,

    Identifier(String),
    Number(i64),
    Float(f64),
    String(String),

    LParen,
    RParen,
    LBrace,
    RBrace,
    Colon,
    Comma,
    Arrow,
    Dot,

    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Assign,

    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    EqualEqual,
    NotEqual,

    /// A character the lexer does not recognise.
    ///
    /// This variant exists so `next_token` can always make progress. The
    /// previous fallback returned an empty `Identifier` without advancing,
    /// which produced an endless token stream and hung the parser on any input
    /// containing an unsupported character.
    Unknown(char),

    Eof,
}
