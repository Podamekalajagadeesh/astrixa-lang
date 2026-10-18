//! Terminology and robustness guards for the lexer.
//!
//! The compiler used to hang on some inputs rather than report an error. These
//! tests exist mainly to fail *quickly*: a regression shows up as a stuck test
//! run, not as a silent infinite loop in CI.

use astrixa::lexer::Lexer;
use astrixa::pipeline::compile_to_wat;
use astrixa::token::Token;

/// Collect at most `limit` tokens, so a runaway stream cannot hang the test.
fn tokenize(src: &str, limit: usize) -> Vec<Token> {
    let mut lexer = Lexer::new(src);
    let mut out = Vec::new();
    for _ in 0..limit {
        let tok = lexer.next_token();
        let done = tok == Token::Eof;
        out.push(tok);
        if done {
            break;
        }
    }
    out
}

#[test]
fn block_comments_are_skipped() {
    let toks = tokenize("/* a comment */ fn", 32);
    assert_eq!(
        toks[0],
        Token::Fn,
        "comment should not produce tokens: {toks:?}"
    );
    assert_eq!(toks[1], Token::Eof);
}

#[test]
fn multiline_block_comments_are_skipped() {
    // The regression: `[` inside a comment used to fall through to
    // `read_identifier`, which returned an empty identifier without advancing,
    // so the token stream never ended and the parser spun forever.
    let src =
        "/*\n * ASTRIXA AI Example\n * Output:\n *   [AI] Generating response...\n */\nfn main { }";
    let toks = tokenize(src, 64);
    assert_eq!(
        toks.last(),
        Some(&Token::Eof),
        "token stream must terminate: {toks:?}"
    );
    assert_eq!(toks[0], Token::Fn);
}

#[test]
fn unterminated_block_comment_terminates() {
    // No `*/` anywhere. Must still reach EOF rather than loop.
    let toks = tokenize("/* never closed", 32);
    assert_eq!(toks.last(), Some(&Token::Eof), "must terminate: {toks:?}");
}

#[test]
fn unsupported_characters_make_progress_and_terminate() {
    // Every one of these used to produce an endless run of `Identifier("")`.
    for src in ["[", "]", "@", "#", "$", "\\", "^", "&", "?", "~", "|", ";"] {
        let toks = tokenize(src, 16);
        assert_eq!(
            toks.last(),
            Some(&Token::Eof),
            "input {src:?} did not terminate: {toks:?}"
        );
    }
}

#[test]
fn unsupported_character_is_reported_as_an_error() {
    let err = compile_to_wat("fn main { let x = @ }", None).expect_err("'@' is not valid syntax");
    let msg = err.to_string();
    // Whether it is caught at statement level or in expression position, the
    // diagnostic has to name the offending character.
    assert!(
        msg.contains('@'),
        "expected the character in the message, got: {msg}"
    );
}

#[test]
fn real_source_with_brackets_in_comments_compiles() {
    // `examples/ai.ax` hung the compiler before block comments were supported.
    let source = "/*\n * [AI] demo\n */\nfn main { print(\"[AI] hi\") }";
    let wat = compile_to_wat(source, None).expect("should compile");
    // `print_text` since RFC 0009, which is the only text import: a literal is
    // stored NUL-terminated, so it reaches the host as one pointer like every
    // other string.
    assert!(wat.contains("print_text"), "should emit the print import");
}
