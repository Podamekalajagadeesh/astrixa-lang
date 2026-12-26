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
    /// `struct` - a record declaration. See RFC 0004.
    Struct,
    True,
    False,

    Identifier(String),
    Number(i64),
    /// Unsigned 64-bit integer literal written with `u64` suffix (e.g. `1u64`, `0xffu64`).
    /// Kept separate from `Number(i64)` so existing Int/i32 behavior is unchanged and the
    /// full U64 range is represented losslessly.
    U64(u64),
    /// Invalid numeric literal (overflow/malformed suffix). Carries a diagnostic message.
    InvalidNumber(String),
    Float(f64),
    String(String),

    LParen,
    /// A statement terminator. Optional: the language reads a statement list by
    /// looking for the next keyword or `}`, so `;` may appear and mean nothing
    /// rather than being required. Accepting it is what lets the examples in this
    /// repository, which terminate their statements, parse.
    Semi,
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

impl Token {
    /// How to name this token in a diagnostic.
    ///
    /// `Debug` would render the token's source spelling for some variants
    /// (`Number(5)`) and its variant name for others (`LBrace`), which reads
    /// like a crash dump in an error message the user has to act on.
    pub fn describe(&self) -> String {
        match self {
            Token::Identifier(name) => name.clone(),
            Token::Number(n) => n.to_string(),
            Token::U64(n) => format!("{n}u64"),
            Token::InvalidNumber(s) => s.clone(),
            Token::Float(f) => f.to_string(),
            Token::String(s) => format!("\"{s}\""),
            Token::Unknown(ch) => ch.to_string(),
            other => format!("{other:?}"),
        }
    }
}
