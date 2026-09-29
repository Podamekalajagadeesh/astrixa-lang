//! A function's body is the program, so a function without one is an error.
//!
//! The parser used to fall back to an empty body when it did not find `{` after
//! the parameter list. That default was not a convenience; it silently discarded
//! code.
//!
//! The language allows a parameter to be annotated (`fn add(a: int, b: int)`)
//! but has no syntax for a return type, so `-> int` is a natural thing to write
//! and it is exactly what broke. On seeing `->` where the body should start, the
//! parser produced a function with no body at all; the `->`, the `int`, and then
//! the entire block were subsequently skipped as unrecognised top-level tokens.
//!
//! `examples/math-package/src/index.ax` and `examples/ai-tools-package/src/index.ax`
//! are written that way. They compiled, type-checked, exported twelve functions
//! between them, and every one of them returned zero:
//!
//! ```wat
//! (func $add (param i32) (param i32) (result i32)
//!   i32.const 0
//!   return
//! )
//! ```
//!
//! That module is valid WebAssembly. `compiler/tests/wat_validity.rs` checks
//! that examples produce *valid* modules, and validity is not correctness - so
//! the example suite passed with a library whose every function was `0`.
//! Requiring the body turns that into a compile error naming the annotation.

use astrixa::pipeline::compile_to_wat;

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

#[test]
fn a_return_type_annotation_is_read_rather_than_skipped() {
    // This test used to assert the opposite: that `-> int` was *rejected* as a
    // missing body. It was written that way because the parser could not read the
    // annotation, and the fix for the `i32.const 0; return` incident was to refuse
    // it rather than to misread it — which was right at the time and left the
    // syntax missing. RFC 0008 reads it.
    //
    // The regression it was written for is now asserted directly instead, and
    // harder: the body has to survive, or the file is an `i32.const 0` module with
    // a type annotation on it, which is the incident wearing a different hat.
    let source =
        "fn add(a: int, b: int) -> int {\n  return a + b\n}\nfn main { println(add(2, 3)) }\n";
    let wat = compile_to_wat(source, None).expect("a return annotation is legal as of RFC 0008");

    let body = wat
        .split("(func $add")
        .nth(1)
        .and_then(|rest| rest.split("(export \"add\"").next())
        .expect("$add should be in the module");
    assert!(
        body.contains("i32.add"),
        "add(2, 3) is 5, so the body should compute it rather than return 0: {body}"
    );
    assert!(
        !body.contains("i32.const 0"),
        "and it must not have compiled to a constant zero: {body}"
    );
}

#[test]
fn a_malformed_annotation_says_what_is_wrong_with_the_annotation() {
    // The message that used to be here said "a function's return type cannot be
    // written", which was advice to delete the annotation. The annotation is
    // legal, so the only reason to be here is that something about it is wrong,
    // and the message should say which part.
    let msg = error_for("fn add(a: int, b: int) -> {\n  return a + b\n}\n");
    assert!(
        msg.contains("after '->'"),
        "an arrow with no type name should say so: {msg}"
    );
    assert!(
        msg.contains("-> type"),
        "and the help should show the shape: {msg}"
    );
}

#[test]
fn a_tuple_return_is_reported_as_a_tuple_rather_than_a_missing_type_name() {
    // `stdlib/crypto.ax` is written with `-> (string, string)`. Reported as
    // "expected a type name" that sends a reader looking for a missing name; it is
    // a tuple, and tuples are a separate feature.
    let msg = error_for("fn pair() -> (int, int) {\n  return 1\n}\n");
    assert!(
        msg.contains("tuple"),
        "a tuple return should be named as one: {msg}"
    );
}

#[test]
fn a_function_with_no_body_and_no_annotation_is_still_an_error() {
    let msg = error_for("fn main\n");
    assert!(msg.contains("has no body"), "unexpected message: {msg}");
    // And it should say what it found, which is not an arrow.
    assert!(
        !msg.contains("return type"),
        "an unterminated declaration is not a return type annotation: {msg}"
    );
}

#[test]
fn an_exported_function_needs_a_body_too() {
    // Still an error with no body — the annotation is legal, the missing body is
    // not, and the two are separate questions.
    let msg = error_for("export fn add(a: int, b: int) -> int\n");
    assert!(msg.contains("has no body"), "unexpected message: {msg}");
}

#[test]
fn a_function_whose_body_is_missing_is_not_silently_empty() {
    // The specific regression: the module below used to be produced with no
    // error at all. Assert that it is now a compile failure, and separately that
    // the same source with the annotation removed compiles to a real body - so
    // this cannot be satisfied by refusing the program for some other reason.
    // The annotation is legal, so this can no longer be about the annotation. It
    // is about a declaration that ends after its parameters: that is still an
    // error, and the incident was exactly this case being silently defaulted.
    let truncated = "export fn add(a: int, b: int) -> int\n";
    assert!(
        compile_to_wat(truncated, None).is_err(),
        "a declaration with no body must not compile"
    );

    let without_annotation =
        "export fn add(a: int, b: int) {\n  return a + b\n}\nfn main { println(add(2, 3)) }\n";
    let wat =
        compile_to_wat(without_annotation, None).expect("the same function without `->` compiles");

    // Scoped to `$add`'s own body rather than the whole module: `main` returns 0
    // by design, so an `i32.const 0` elsewhere is not evidence of an empty body.
    let body = wat
        .split("(func $add")
        .nth(1)
        .and_then(|rest| rest.split("(export \"add\"").next())
        .expect("$add should be in the module");
    assert!(
        body.contains("i32.add"),
        "add(2, 3) is 5, so the body should compute it: {body}"
    );
}

#[test]
fn a_legitimate_bodyless_looking_declaration_still_compiles() {
    // An empty pair of braces is a body, and has always been allowed.
    compile_to_wat("fn nothing() {}\nfn main {}\n", None).expect("an empty body is allowed");
}

#[test]
fn the_bundled_example_packages_are_where_the_annotation_bug_lives() {
    // `examples/math-package` and `examples/ai-tools-package` are the two files
    // that were compiled to `i32.const 0; return` for every function, and this
    // test is why the parser now requires a body.
    //
    // It used to assert that both failed with "has no body", which was true only
    // because the parser could not read `-> int`. RFC 0008 reads it, so
    // `math-package` now compiles and is no longer in
    // `KNOWN_UNCOMPILABLE_EXAMPLES`. What is left is the check that actually
    // matters and was true all along: every function in the package computes
    // something, and none of them is a constant.
    let math_package = std::fs::read_to_string("../examples/math-package/src/index.ax")
        .expect("math-package should be readable");

    let wat = compile_to_wat(&math_package, None)
        .expect("math-package has no annotation, recursion, or other reason to fail");

    for name in ["add", "subtract", "multiply", "divide", "abs"] {
        let body = wat
            .split(&format!("(func ${name}"))
            .nth(1)
            .and_then(|rest| rest.split("(export").next())
            .unwrap_or_else(|| panic!("${name} should be in the module"));
        assert!(
            !body.contains("i32.const 0\n    return"),
            "${name} compiled to a constant zero. Every function in this package returned \
             zero for every argument once, and a test that only checks the module validates \
             cannot tell that from working"
        );
    }

    // The one that is still listed, and why.
    let ai_tools = std::fs::read_to_string("../examples/ai-tools-package/src/index.ax")
        .expect("ai-tools-package should be readable");
    let message = compile_to_wat(&ai_tools, None)
        .err()
        .map(|e| e.to_string())
        .expect(
            "ai-tools-package concatenates strings, which the language does not implement, \
             so it should still be listed in KNOWN_UNCOMPILABLE_EXAMPLES",
        );
    assert!(
        message.contains("concatenat"),
        "and the reason should be the concatenation, not a return annotation: {message}"
    );
}
