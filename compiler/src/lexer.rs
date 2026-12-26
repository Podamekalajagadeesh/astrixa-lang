use crate::ast::Pos;
use crate::token::Token;

/// Turns source into tokens.
///
/// `Clone` is derived because the parser looks ahead two tokens to tell a record
/// literal from a block, and restoring a saved lexer is cheaper and clearer than
/// threading a peek buffer through every call.
#[derive(Debug, Clone)]
pub struct Lexer {
    input: Vec<char>,
    position: usize,
    pub line: usize,
    pub column: usize,
    /// Where the token returned by the most recent `next_token` began.
    ///
    /// Set immediately after `skip_whitespace` and before the token's first
    /// character is read, which is the whole contract: once `next_token` returns,
    /// this is the start of the token it returned. The parser reads it to fill in
    /// an AST span, and it is one field rather than a spanned `Token` so that
    /// `Token` stays a bare enum and its 52 variants and 142 use sites in the
    /// parser do not move. See RFC 0006.
    ///
    /// `skip_whitespace` has to be skipped *first*. After a token is read,
    /// `line`/`column` describe the character just past it, and the next
    /// `next_token` advances past whatever whitespace follows — so those two
    /// fields are the start of the next token plus its leading whitespace, and a
    /// column read from them drifts by the width of that whitespace.
    pub token_start: Pos,
}

impl Lexer {
    pub fn new(input: &str) -> Self {
        Self {
            input: input.chars().collect(),
            position: 0,
            line: 1,
            column: 1,
            token_start: Pos { line: 1, column: 1 },
        }
    }

    pub fn next_token(&mut self) -> Token {
        self.skip_whitespace();
        self.token_start = Pos {
            line: self.line,
            column: self.column,
        };

        if self.position >= self.input.len() {
            return Token::Eof;
        }

        let ch = self.input[self.position];

        match ch {
            '(' => self.simple(Token::LParen),
            ';' => self.simple(Token::Semi),
            '[' => self.simple(Token::LBracket),
            ']' => self.simple(Token::RBracket),
            ')' => self.simple(Token::RParen),
            '{' => self.simple(Token::LBrace),
            '}' => self.simple(Token::RBrace),
            '+' => self.simple(Token::Plus),
            '-' => self.simple(Token::Minus),
            '*' => self.simple(Token::Star),
            '/' => self.simple(Token::Slash),
            '%' => self.simple(Token::Percent),
            ':' => self.simple(Token::Colon),
            ',' => self.simple(Token::Comma),
            '.' => self.peek_dot(),
            '=' => self.peek_two_char_op(),
            // `&&` and `||` before their single-character neighbours, so the
            // two-character forms are not swallowed.
            '&' => self.peek_and_and(),
            '|' => self.peek_or_or(),
            '!' => self.peek_bang_or_not_equal(),
            '<' => self.peek_less(),
            '>' => self.peek_greater(),
            '"' => self.read_string(),
            _ if ch.is_numeric() => self.read_number(),
            // Only a real identifier start may reach `read_identifier`.
            // Anything else is consumed here so the token stream always moves
            // forward; otherwise the parser loops forever on input containing
            // an unsupported character such as `[` or `@`.
            _ if ch.is_alphabetic() || ch == '_' => self.read_identifier(),
            _ => {
                self.advance();
                Token::Unknown(ch)
            }
        }
    }

    fn simple(&mut self, tok: Token) -> Token {
        self.advance();
        tok
    }

    fn advance(&mut self) {
        if self.position < self.input.len() {
            if self.input[self.position] == '\n' {
                self.line += 1;
                self.column = 1;
            } else {
                self.column += 1;
            }
            self.position += 1;
        }
    }

    fn skip_whitespace(&mut self) {
        loop {
            if self.position >= self.input.len() {
                return;
            }

            if self.input[self.position].is_whitespace() {
                self.advance();
            } else if self.position + 1 < self.input.len()
                && self.input[self.position] == '/'
                && self.input[self.position + 1] == '/'
            {
                // Skip single-line comment
                self.advance(); // skip first /
                self.advance(); // skip second /
                while self.position < self.input.len() && self.input[self.position] != '\n' {
                    self.advance();
                }
            } else if self.position + 1 < self.input.len()
                && self.input[self.position] == '/'
                && self.input[self.position + 1] == '*'
            {
                // Skip block comment. The examples and README use these, and
                // without support they lexed as `/` `*` followed by the body,
                // which the parser could not consume.
                self.advance(); // skip '/'
                self.advance(); // skip '*'
                loop {
                    if self.position >= self.input.len() {
                        // Unterminated block comment: stop at end of input
                        // rather than spinning forever looking for `*/`.
                        return;
                    }
                    if self.input[self.position] == '*'
                        && self.position + 1 < self.input.len()
                        && self.input[self.position + 1] == '/'
                    {
                        self.advance(); // skip '*'
                        self.advance(); // skip '/'
                        break;
                    }
                    self.advance();
                }
            } else {
                return;
            }
        }
    }

    fn read_identifier(&mut self) -> Token {
        let start = self.position;

        while self.position < self.input.len()
            && (self.input[self.position].is_alphanumeric() || self.input[self.position] == '_')
        {
            self.advance();
        }

        let text: String = self.input[start..self.position].iter().collect();

        match text.as_str() {
            "fn" => Token::Fn,
            "let" => Token::Let,
            "return" => Token::Return,
            "if" => Token::If,
            "else" => Token::Else,
            "while" => Token::While,
            "for" => Token::For,
            "break" => Token::Break,
            "continue" => Token::Continue,
            "panic" => Token::Panic, // STEP 48: Panic keyword
            "try" => Token::Try,
            "catch" => Token::Catch,
            "match" => Token::Match,
            "import" => Token::Import, // STEP 49: Import keyword
            "export" => Token::Export, // STEP 49: Export keyword
            // RFC 0004. A reserved word, so a program with a variable named
            // `struct` stops compiling. None in this repository does.
            "struct" => Token::Struct,
            "true" => Token::True,
            "false" => Token::False,
            _ => Token::Identifier(text),
        }
    }

    fn peek_two_char_op(&mut self) -> Token {
        if self.position + 1 < self.input.len() {
            let next = self.input[self.position + 1];
            if next == '=' {
                self.advance();
                self.advance();
                Token::EqualEqual
            } else if next == '>' {
                self.advance();
                self.advance();
                Token::FatArrow
            } else {
                self.simple(Token::Assign)
            }
        } else {
            self.simple(Token::Assign)
        }
    }

    /// `.` for module access, or `..` for a range. The two-character form is
    /// checked first, so `0..5` is not read as a module access.
    fn peek_dot(&mut self) -> Token {
        if self.position + 1 < self.input.len() && self.input[self.position + 1] == '.' {
            self.advance();
            self.advance();
            Token::DotDot
        } else {
            self.advance();
            Token::Dot // STEP 49: Module access
        }
    }

    fn peek_bang_or_not_equal(&mut self) -> Token {
        if self.position + 1 < self.input.len() && self.input[self.position + 1] == '=' {
            self.advance();
            self.advance();
            Token::NotEqual
        } else {
            self.advance();
            Token::Bang
        }
    }

    fn peek_and_and(&mut self) -> Token {
        if self.position + 1 < self.input.len() && self.input[self.position + 1] == '&' {
            self.advance();
            self.advance();
            Token::AndAnd
        } else {
            self.advance();
            Token::Unknown('&')
        }
    }

    fn peek_or_or(&mut self) -> Token {
        if self.position + 1 < self.input.len() && self.input[self.position + 1] == '|' {
            self.advance();
            self.advance();
            Token::OrOr
        } else {
            self.advance();
            Token::Unknown('|')
        }
    }

    fn peek_less(&mut self) -> Token {
        if self.position + 1 < self.input.len() && self.input[self.position + 1] == '=' {
            self.advance();
            self.advance();
            Token::LessEqual
        } else {
            self.simple(Token::Less)
        }
    }

    fn peek_greater(&mut self) -> Token {
        if self.position + 1 < self.input.len() && self.input[self.position + 1] == '=' {
            self.advance();
            self.advance();
            Token::GreaterEqual
        } else {
            self.simple(Token::Greater)
        }
    }

    fn read_number(&mut self) -> Token {
        let start = self.position;
        let mut is_float = false;

        // Hex integer literal: 0xFF / 0xFFu64
        if self.position + 2 < self.input.len()
            && self.input[self.position] == '0'
            && (self.input[self.position + 1] == 'x' || self.input[self.position + 1] == 'X')
            && self.input[self.position + 2].is_ascii_hexdigit()
        {
            self.advance(); // 0
            self.advance(); // x/X
            while self.position < self.input.len() && self.input[self.position].is_ascii_hexdigit()
            {
                self.advance();
            }
            let digits: String = self.input[start + 2..self.position].iter().collect();
            if self.peek_u64_suffix() {
                if self.u64_suffix_has_valid_boundary() {
                    self.consume_u64_suffix();
                    return match u64::from_str_radix(&digits, 16) {
                        Ok(num) => Token::U64(num),
                        Err(_) => {
                            let raw: String = self.input[start..self.position].iter().collect();
                            Token::InvalidNumber(format!(
                                "hex U64 literal '{}' overflows u64 (max 0xffffffffffffffff)",
                                raw
                            ))
                        }
                    };
                }
                // malformed suffix like 0xffu64x
                let bad = self.consume_invalid_suffix_text();
                let raw = format!("0x{}{}", digits, bad);
                return Token::InvalidNumber(format!(
                    "malformed u64 suffix in integer literal '{}'",
                    raw
                ));
            }
            if self.peek_u_suffix_start() {
                let bad = self.consume_invalid_suffix_text();
                let raw = format!("0x{}{}", digits, bad);
                return Token::InvalidNumber(format!(
                    "malformed integer suffix in literal '{}'",
                    raw
                ));
            }
            return match i64::from_str_radix(&digits, 16) {
                Ok(num) => Token::Number(num),
                Err(_) => Token::Identifier(self.input[start..self.position].iter().collect()),
            };
        }

        // Read integer part
        while self.position < self.input.len() && self.input[self.position].is_numeric() {
            self.advance();
        }

        // Check for decimal point
        if self.position < self.input.len() && self.input[self.position] == '.' {
            // Look ahead to ensure it's a float, not module access
            if self.position + 1 < self.input.len() && self.input[self.position + 1].is_numeric() {
                is_float = true;
                self.advance(); // consume '.'

                // Read fractional part
                while self.position < self.input.len() && self.input[self.position].is_numeric() {
                    self.advance();
                }
            }
        }

        let text: String = self.input[start..self.position].iter().collect();

        if is_float {
            if let Ok(num) = text.parse::<f64>() {
                Token::Float(num)
            } else {
                Token::Identifier(text)
            }
        } else {
            if self.peek_u64_suffix() {
                if self.u64_suffix_has_valid_boundary() {
                    self.consume_u64_suffix();
                    return match text.parse::<u64>() {
                        Ok(num) => Token::U64(num),
                        Err(_) => {
                            let raw: String = self.input[start..self.position].iter().collect();
                            Token::InvalidNumber(format!(
                                "decimal U64 literal '{}' overflows u64 (max 18446744073709551615)",
                                raw
                            ))
                        }
                    };
                }
                let bad = self.consume_invalid_suffix_text();
                let raw = format!("{}{}", text, bad);
                return Token::InvalidNumber(format!(
                    "malformed u64 suffix in integer literal '{}'",
                    raw
                ));
            }
            if self.peek_u_suffix_start() {
                let bad = self.consume_invalid_suffix_text();
                let raw = format!("{}{}", text, bad);
                return Token::InvalidNumber(format!(
                    "malformed integer suffix in literal '{}'",
                    raw
                ));
            }
            if let Ok(num) = text.parse::<i64>() {
                Token::Number(num)
            } else {
                Token::Identifier(text)
            }
        }
    }

    fn peek_u64_suffix(&self) -> bool {
        self.position + 3 <= self.input.len()
            && self.input[self.position] == 'u'
            && self.input[self.position + 1] == '6'
            && self.input[self.position + 2] == '4'
    }

    fn u64_suffix_has_valid_boundary(&self) -> bool {
        self.position + 3 == self.input.len() || {
            let c = self.input[self.position + 3];
            !(c.is_alphanumeric() || c == '_')
        }
    }

    fn consume_u64_suffix(&mut self) {
        self.advance(); // u
        self.advance(); // 6
        self.advance(); // 4
    }

    fn peek_u_suffix_start(&self) -> bool {
        self.position < self.input.len() && self.input[self.position] == 'u'
    }

    fn consume_invalid_suffix_text(&mut self) -> String {
        let start = self.position;
        while self.position < self.input.len() {
            let c = self.input[self.position];
            if c.is_alphanumeric() || c == '_' {
                self.advance();
            } else {
                break;
            }
        }
        self.input[start..self.position].iter().collect()
    }

    fn read_string(&mut self) -> Token {
        self.advance(); // consume opening quote
        let mut result = String::new();

        while self.position < self.input.len() && self.input[self.position] != '"' {
            if self.input[self.position] == '\\' && self.position + 1 < self.input.len() {
                self.advance();
                match self.input[self.position] {
                    'n' => result.push('\n'),
                    'r' => result.push('\r'),
                    't' => result.push('\t'),
                    '\\' => result.push('\\'),
                    '"' => result.push('"'),
                    _ => {
                        result.push('\\');
                        result.push(self.input[self.position]);
                    }
                }
            } else {
                result.push(self.input[self.position]);
            }
            self.advance();
        }

        if self.position < self.input.len() && self.input[self.position] == '"' {
            self.advance(); // consume closing quote
        }

        Token::String(result)
    }
}
