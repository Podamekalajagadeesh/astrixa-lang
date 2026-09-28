#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Fn,
    Let,
    Return,
    If,
    Else,
    While,
    For,
    Break,
    Continue,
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
    LBracket,
    RBracket,
    RParen,
    LBrace,
    RBrace,
    Colon,
    Comma,
    Arrow,
    Dot,
    /// `..`, the half-open range in `for i in 0..10`.
    DotDot,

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

    /// `&&`, `||` and `!`.
    ///
    /// These were in the IR and the codegen from the start, unreachable because
    /// the lexer had no token for them: `&&` was two unknown characters and `!`
    /// alone lexed as the identifier "!", so a logical condition was a syntax
    /// error rather than a missing feature.
    AndAnd,
    OrOr,
    Bang,

    /// A character the lexer does not recognise.
    ///
    /// This variant exists so `next_token` can always make progress. The
    /// previous fallback returned an empty `Identifier` without advancing,
    /// which produced an endless token stream and hung the parser on any input
    /// containing an unsupported character.
    Unknown(char),

    Eof,
}
