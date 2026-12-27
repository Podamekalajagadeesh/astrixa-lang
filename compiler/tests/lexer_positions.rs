//! The lexer's position contract, which RFC 0006's whole design leans on.
//!
//! Two facts, neither enforced by the type system, and both of them load-bearing:
//!
//! 1. **After `next_token` returns, `token_start` is where the token it returned
//!    began.** The parser reads that field for AST span starts and syntax-error
//!    positions.
//!
//! 2. **`peek_ahead` cannot move the real position,** because it clones the lexer
//!    rather than advancing it. A parser that looked ahead in place would keep
//!    fact 1 true and fact 2 false, and the result would be spans that are subtly
//!    wrong in exactly the programs that use lookahead — record literals, `if`
//!    blocks starting with a call — with nothing to attribute it to.
//!
//! 3. **A span ends after the last token consumed, not after the lookahead.**
//!    `Parser::advance` records that end before asking the lexer for another token.
//!
//! These invariants are not enforced by the type system. This file is why a
//! type-error test is not the only thing guarding them.

use astrixa::ast::Pos;
use astrixa::lexer::Lexer;
use astrixa::token::Token;

fn pos(line: usize, column: usize) -> Pos {
    Pos { line, column }
}

/// A lexer over `source`, already positioned at the first token.
fn at_first_token(source: &str) -> Lexer {
    let mut lexer = Lexer::new(source);
    lexer.next_token();
    lexer
}

#[test]
fn token_start_is_where_the_token_returned_began() {
    // One token per line, so the column is trivially checkable and a token that
    // started on the wrong line cannot pass.
    let source = "fn let 42\nlet \"x\"\nlet true";
    let mut lexer = Lexer::new(source);

    let expected = [
        (1, 1, Token::Fn),
        (1, 4, Token::Let),
        (1, 8, Token::Number(42)),
        (2, 1, Token::Let),
        (2, 5, Token::String("x".to_string())),
        (3, 1, Token::Let),
        (3, 5, Token::True),
    ];

    for (line, column, want) in expected {
        let got = lexer.next_token();
        assert_eq!(
            (lexer.token_start.line, lexer.token_start.column),
            (line, column),
            "token_start was {:?} but should be {line}:{column} for {got:?}",
            lexer.token_start
        );
        assert_eq!(
            got, want,
            "the token itself is wrong, so the test's own layout is wrong"
        );
    }
}

#[test]
fn token_start_skips_leading_whitespace_rather_than_pointing_after_the_last_token() {
    // The failure this guards is specific: `line`/`column` after a token describe
    // the character just *past* it, and the next `next_token` advances over
    // whitespace. Reading those two fields instead of `token_start` would give
    // line 1 column 2 here instead of column 6.
    let mut lexer = Lexer::new("a  \n      b");

    assert_eq!(lexer.next_token(), Token::Identifier("a".to_string()));
    // Still pointing after `a`, before the whitespace is consumed.
    assert_eq!(lexer.token_start, pos(1, 1));

    assert_eq!(lexer.next_token(), Token::Identifier("b".to_string()));
    assert_eq!(
        lexer.token_start,
        pos(2, 7),
        "leading whitespace on the line must not push the recorded start along with it"
    );

    // And the distinction that makes it matter: the raw position is *not* the
    // answer, so the two cannot silently be used interchangeably.
    assert_ne!(
        Pos {
            line: lexer.line,
            column: lexer.column
        },
        pos(2, 7),
        "the post-token position should differ from the token start; if these ever \
         agree this test has stopped testing anything"
    );
}

#[test]
fn token_start_past_the_end_is_the_end_and_not_a_stale_position() {
    // `next_token` sets `token_start` before the end-of-input check, so the `Eof`
    // it returns carries the position just past the last character. That is
    // deliberate: the alternative is leaving `token_start` describing the *last
    // real token*, which would mean a field whose value depends on which token
    // you asked about last, and a parser asking "where am I" at the end of a file
    // would get told it was somewhere in the middle of it.
    //
    // It is harmless because nothing reads `token_start` for `Eof`. A span's
    // start is read when `current` is a real token, and its end is captured by
    // the parser before it asks the lexer for another token. This test records
    // the lexer contract without making the EOF token responsible for span ends.
    let mut lexer = Lexer::new("a");
    assert_eq!(lexer.next_token(), Token::Identifier("a".to_string()));
    assert_eq!(lexer.token_start, pos(1, 1));

    assert_eq!(lexer.next_token(), Token::Eof);
    assert_eq!(
        lexer.token_start,
        Pos { line: 1, column: 2 },
        "at Eof, token_start should be the position past the last character"
    );

    // And it stays there rather than wandering, so repeated reads at the end are
    // stable.
    let at_end = lexer.token_start;
    assert_eq!(lexer.next_token(), Token::Eof);
    assert_eq!(lexer.token_start, at_end);
}

#[test]
fn cloning_the_lexer_leaves_the_original_position_untouched() {
    // The `peek_ahead` guarantee, stated on the thing the parser actually does.
    // `Parser::peek_ahead` is `let mut lexer = self.lexer.clone()` followed by
    // reads from the copy, so this is the whole mechanism; the parser-level
    // consequences are checked by the diagnostics tests.
    let source = "fn let 42\nlet true";
    let mut lexer = at_first_token(source);
    assert_eq!(lexer.next_token(), Token::Let);
    assert_eq!(lexer.next_token(), Token::Number(42));
    let real_start = lexer.token_start;

    // Two tokens of lookahead, as `at_record_literal` does.
    let mut lookahead = lexer.clone();
    lookahead.next_token();
    lookahead.next_token();

    assert_eq!(
        lexer.token_start, real_start,
        "reading ahead on a clone moved the real lexer's recorded position"
    );
    assert_eq!(
        lexer.next_token(),
        Token::Let,
        "and the real lexer lost its place"
    );
}
