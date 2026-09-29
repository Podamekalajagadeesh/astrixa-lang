//! The top level of a file is a list of declarations, and anything else there is
//! a mistake worth reporting.
//!
//! The parser used to advance past any token it did not recognise at the top
//! level and carry on. That silence was not neutral: it made two quite different
//! failures look like success, and both of them produce a module that validates.
//!
//! The first is a mistyped declaration, which simply disappeared.
//!
//! The second is worse. `contract` is not a keyword, and a `{ ... }` is not a
//! declaration, so a contract-shaped program had the header and the braces
//! skipped and the `fn`s inside it read as ordinary top-level functions. It
//! compiled to exactly the module the same functions would have produced
//! without the header. Nothing in the output says "contract", so reading that
//! module as a compiled contract is an easy mistake to make - which is how
//! `docs/STATUS_REFERENCE.md` came to call the contract language a
//! proof-of-concept.
//!
//! Both now fail, and the `contract` case says what is actually missing rather
//! than reporting a stray identifier.

use astrixa::pipeline::compile_to_wat;

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

#[test]
fn a_mistyped_declaration_is_reported_rather_than_dropped() {
    // `fnn` instead of `fn`. This compiled to an empty module.
    let msg = error_for("fnn main { }\n");
    assert!(
        msg.contains("'fnn'"),
        "the diagnostic should name the token that cannot start a declaration: {msg}"
    );
    assert!(
        msg.contains("cannot start a declaration"),
        "unexpected message: {msg}"
    );
}

#[test]
fn the_diagnostic_says_what_a_top_level_declaration_can_be() {
    let msg = error_for("fnn main { }\n");
    assert!(
        msg.contains("'fn'") && msg.contains("'import'"),
        "the help should list what is allowed at the top level: {msg}"
    );
}

#[test]
fn contract_syntax_is_rejected_and_says_the_contract_language_is_absent() {
    // This used to compile to the module below, with no error:
    //
    //   contract C {
    //     fn transfer(to, amount) { println(42) }
    //   }
    //
    // `contract` and `C` skipped as unknown tokens, the braces skipped, and
    // `transfer` read as a normal top-level function.
    let msg = error_for("contract C {\n  fn transfer(to, amount) { println(42) }\n}\n");
    assert!(
        msg.contains("'contract'"),
        "the diagnostic should name `contract`: {msg}"
    );
    assert!(
        msg.contains("no contract language"),
        "the help should say the language is absent rather than reporting a stray \
         word: {msg}"
    );
}

#[test]
fn the_contract_message_is_not_used_for_an_ordinary_mistake() {
    // The contract wording is specific enough that applying it to any unknown
    // identifier would be misleading.
    let msg = error_for("frobnicate the widget\nfn main { }\n");
    assert!(
        !msg.contains("no contract language"),
        "a typo should not be reported as a missing contract language: {msg}"
    );
    assert!(msg.contains("'frobnicate'"), "unexpected message: {msg}");
}

#[test]
fn an_empty_contract_body_is_still_an_error() {
    // The header was the whole of the mistake here; with no `fn` inside, the old
    // parser produced a module with nothing in it and reported success.
    let msg = error_for("contract C {\n  whatever\n}\nfn main { }\n");
    assert!(
        msg.contains("cannot start a declaration"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_bare_block_at_the_top_level_is_reported() {
    // Blocks are for scoping inside a function. At the top level one would have
    // been skipped, taking the declarations inside it with it. The error names
    // the first token of the block, which is the identifier before the brace.
    let msg = error_for("C {\n  fn transfer() { println(7) }\n}\nfn main { transfer() }\n");
    assert!(
        msg.contains("cannot start a declaration"),
        "unexpected message: {msg}"
    );
    assert!(msg.contains("'C'"), "unexpected message: {msg}");
}

#[test]
fn a_stray_closing_brace_is_reported() {
    let msg = error_for("fn main { }\n}\n");
    assert!(msg.contains("'}'"), "unexpected message: {msg}");
}

#[test]
fn a_keyword_that_is_not_a_declaration_is_reported() {
    // `let` at the top level would have been skipped along with its expression.
    let msg = error_for("let x = 5\nfn main { }\n");
    assert!(
        msg.contains("cannot start a declaration"),
        "unexpected message: {msg}"
    );
}

#[test]
fn every_declaration_form_still_compiles() {
    // The check is only worth anything if the things that should be allowed are.
    // No `import` here: resolution is a separate concern with its own tests in
    // `imports.rs`, and it would fail on the search path rather than on parsing.
    let source = "\
export fn exported(n: int) { return n + 1 }
fn plain() { return exported(1) }
fn other() { return plain() }
; fn after_semi() { return other() }
fn main { println(after_semi()) }
";
    compile_to_wat(source, None).expect("every declaration form should still parse");
}

#[test]
fn an_import_is_still_a_declaration() {
    // `import` reaches the module loader, so this needs a module that exists.
    // `stdlib/math.ax` does, and `compile_to_wat_with_search_paths` is how a
    // caller points the resolver somewhere specific.
    let wat = astrixa::pipeline::compile_to_wat_with_search_paths(
        "import \"math\"\nfn main { println(math.add(1, 2)) }\n",
        None,
        &[std::path::PathBuf::from("../stdlib")],
    )
    .expect("an import should still resolve")
    .0;
    assert!(
        wat.contains("$math_add"),
        "expected the import to be inlined"
    );
}
