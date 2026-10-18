//! Embedded NUL characters in source string literals (H2).
//!
//! A string is one pointer to NUL-terminated bytes (RFC 0009), so a literal
//! containing a NUL is not the string it appears to be: `len` and `string_eq`
//! stop at the first terminator. Before the check existed, the source literal
//! `"a<NUL>b"` — a real 0x00 byte between the quotes — compiled, compared
//! equal to `"a"`, and reported `len` 1: a validation check could accept text
//! the source did not write. The parser now refuses such a literal at the two
//! places a source literal is built, an expression and a match-pattern
//! literal, which are the only two: imports, record fields, array elements
//! and call arguments all reach one of them.
//!
//! The refusal is about *source* literals. A host builtin returns a pointer to
//! whatever bytes the host wrote, and nothing here claims to police that: the
//! host is trusted with its own buffers in a way source text is not.
//!
//! There is no NUL escape to test as a spelling that *produces* a NUL:
//! `\0` in source is a backslash and a zero, two characters, and that is
//! pinned below so it stays that way.

use astrixa::pipeline::{compile_to_wat, compile_to_wat_with_search_paths};
use std::path::PathBuf;

/// Compile, expecting the embedded-NUL rejection, and return the diagnostic.
fn nul_error_for(source: &str) -> String {
    compile_to_wat(source, Some("nul_test.ax"))
        .expect_err("a string literal with an embedded NUL should not compile")
        .to_string()
}

#[test]
fn a_literal_with_an_embedded_nul_is_rejected() {
    // A real 0x00 byte inside the quotes - Rust's `\0` is exactly that byte,
    // which is also the only way one gets into an Astrixa literal: there is no
    // escape that produces it.
    let message = nul_error_for("fn main {\n  let s = \"a\0b\"\n  println(len(s))\n}\n");

    assert!(
        message.contains("string literal contains a NUL character"),
        "the diagnostic should name the problem: {message}"
    );
    assert!(
        message.contains("NUL"),
        "the diagnostic should say NUL, so a reader can search for the rule: {message}"
    );
    assert!(
        message.contains("nul_test.ax:2"),
        "the diagnostic should point at the literal on line 2: {message}"
    );
}

#[test]
fn the_prior_truncation_bug_is_rejected_before_it_can_run() {
    // The reported sequence, in full: bind `"a<NUL>b"`, compare it against
    // `"a"`, print `len`. Before the check this compiled, printed `equal` and
    // `1` — the equality and the length both stopped at the embedded NUL, so
    // a guard written in Astrixa could accept text the source did not write.
    // Now the source is refused outright, and the comparison never has a
    // chance to be wrong at runtime.
    let message = nul_error_for(
        "fn main {\n  \
           let s = \"a\0b\"\n  \
           if s == \"a\" { println(\"equal\") } else { println(\"different\") }\n  \
           println(len(s))\n}\n",
    );

    assert!(
        message.contains("string literal contains a NUL character"),
        "the program should be rejected at compile time, not run: {message}"
    );
}

#[test]
fn a_match_pattern_literal_with_an_embedded_nul_is_rejected() {
    // The second of the two literal sites. A match arm comparing against
    // `"a<NUL>b"` would otherwise match `"a"`, for the same truncation reason
    // `==` did.
    let message = nul_error_for(
        "fn main {\n  \
           let x = \"b\"\n  \
           match x {\n    \
             \"a\0b\" => println(\"m1\"),\n    \
             _ => println(\"other\"),\n  \
           }\n}\n",
    );

    assert!(
        message.contains("string literal contains a NUL character"),
        "a pattern literal should be refused the same way: {message}"
    );
    assert!(
        message.contains("nul_test.ax:4"),
        "the diagnostic should point at the pattern's literal on line 4: {message}"
    );
}

#[test]
fn a_nul_literal_is_rejected_wherever_in_an_expression_it_is_written() {
    // Every nested position reaches `parse_primary`, but each is pinned so a
    // future refactor cannot route one of them around the check: an argument,
    // an array element, a record field, and the ends of a literal.
    let cases = [
        "fn main {\n  println(\"a\0b\")\n}\n",
        "fn main {\n  let xs = [\"a\0b\"]\n  println(len(xs))\n}\n",
        "struct P { label: string }\nfn main {\n  let p = P { label: \"a\0b\" }\n  println(p.label)\n}\n",
        "fn main {\n  let s = \"\0\"\n  println(len(s))\n}\n",
        "fn main {\n  let s = \"a\0\"\n  println(len(s))\n}\n",
    ];

    for source in cases {
        let message = nul_error_for(source);
        assert!(
            message.contains("string literal contains a NUL character"),
            "expected the NUL rejection for:\n{source}\ngot: {message}"
        );
    }
}

#[test]
fn a_nul_literal_in_an_imported_module_is_rejected() {
    // The loader parses imported sources through the same parser, so the
    // check covers them; this is what proves it rather than assuming it. The
    // diagnostic should name the module, so the error is findable in the file
    // that actually contains the literal (imported sources are labelled by
    // module name, which is this loader's convention for any error in them).
    let dir = std::env::temp_dir().join("astrixa_nul_import");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("stdlib")).expect("create the project");

    // A real 0x00 byte in the module's source, written the same way as above.
    std::fs::write(
        dir.join("stdlib").join("bad.ax"),
        "export fn secret() {\n  return \"a\0b\"\n}\n",
    )
    .expect("write the module");

    let source = "import bad\nfn main {\n  println(bad.secret())\n}\n";
    let search: Vec<PathBuf> = vec![dir.join("stdlib")];
    let err = compile_to_wat_with_search_paths(source, Some("main.ax"), &search)
        .expect_err("an embedded NUL in an imported module should not compile")
        .to_string();

    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        err.contains("string literal contains a NUL character"),
        "the import path should hit the same check: {err}"
    );
    assert!(
        err.contains("bad:2"),
        "the diagnostic should name the module and the literal's line in it: {err}"
    );
}

// ------------------------------------------------- what still has to work

#[test]
fn ordinary_strings_still_compile() {
    compile_to_wat("fn main {\n  println(\"hello\")\n}\n", None).expect("an ordinary literal");
}

#[test]
fn an_empty_string_still_compiles() {
    // The empty string is the terminator alone, which is a different thing
    // from a NUL *inside* text and must keep working.
    let wat = compile_to_wat("fn main {\n  println(\"\")\n}\n", None).expect("an empty literal");
    assert!(
        wat.contains("\"\\00\""),
        "an empty literal is stored as just its terminator:\n{wat}"
    );
}

#[test]
fn a_utf8_string_keeps_its_bytes() {
    // `é` is two bytes in UTF-8, and neither of them is NUL. The data segment
    // hex-escapes them; what matters is that they survive into the module
    // rather than being caught by an over-eager "no control bytes" rule.
    let wat =
        compile_to_wat("fn main {\n  println(\"caf\u{e9}\")\n}\n", None).expect("a UTF-8 literal");
    assert!(
        wat.contains("\\c3\\a9"),
        "the two bytes of `é` should be in the data section:\n{wat}"
    );
}

#[test]
fn quotes_backslashes_and_non_nul_escapes_still_compile() {
    // Every escape the lexer handles: `\n`, `\r`, `\t`, `\\`, `\"` - none of
    // which is, or produces, a NUL.
    let wat = compile_to_wat(
        "fn main {\n  println(\"say \\\"hi\\\" \\\\ line\\nbreak\\ttab\\rret\")\n}\n",
        None,
    )
    .expect("escaped literals");
    assert!(
        wat.contains("say \\\"hi\\\" \\\\ line\\nbreak\\ttab\\rret"),
        "the escapes should reach the data section escaped for WAT:\n{wat}"
    );
}

#[test]
fn the_zero_spelling_is_a_backslash_and_a_zero_not_a_nul() {
    // `\0` is two characters - the lexer's catch-all arm keeps an unrecognised
    // escape as the backslash and the character after it - and the four-byte
    // literal `a\0b` is *not* the one-byte string `a`. Pinned from the data
    // section: the backslash is escaped, the zero is a plain byte, and the
    // terminator follows all of it.
    let wat = compile_to_wat("fn main {\n  println(len(\"a\\0b\"))\n}\n", None)
        .expect("`\\0` is not a NUL and should compile");
    assert!(
        wat.contains("\"a\\\\0b\\00\""),
        "the literal should be stored as a, backslash, zero, b, terminator:\n{wat}"
    );
}
