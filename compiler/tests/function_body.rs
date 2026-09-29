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
fn a_return_type_annotation_is_reported_as_a_missing_body() {
    let msg = error_for("fn add(a: int, b: int) -> int {\n  return a + b;\n}\n");
    assert!(
        msg.contains("has no body"),
        "the diagnostic should say the body is missing: {msg}"
    );
    assert!(
        msg.contains("add"),
        "the diagnostic should name the function: {msg}"
    );
}

#[test]
fn the_message_explains_that_a_return_type_cannot_be_written() {
    // The annotation is the overwhelmingly common cause, and the message that
    // only said "no body" would send the reader looking for a missing brace.
    let msg = error_for("fn add(a: int, b: int) -> int {\n  return a + b;\n}\n");
    assert!(
        msg.contains("return type") && msg.contains("->"),
        "the help should name the return type annotation: {msg}"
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
    let msg = error_for("export fn add(a: int, b: int) -> int {\n  return a + b;\n}\n");
    assert!(msg.contains("has no body"), "unexpected message: {msg}");
}

#[test]
fn a_function_whose_body_is_missing_is_not_silently_empty() {
    // The specific regression: the module below used to be produced with no
    // error at all. Assert that it is now a compile failure, and separately that
    // the same source with the annotation removed compiles to a real body - so
    // this cannot be satisfied by refusing the program for some other reason.
    let with_annotation = "export fn add(a: int, b: int) -> int {\n  return a + b;\n}\n";
    assert!(
        compile_to_wat(with_annotation, None).is_err(),
        "a function with no body must not compile"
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
fn the_bundled_example_packages_now_fail_loudly() {
    // Both are `examples/*-package/src/index.ax` and both write `-> int`. They
    // are in `KNOWN_UNCOMPILABLE_EXAMPLES` in `wat_validity.rs`; this test is
    // here so that the reason they are listed is executable too, rather than
    // only being prose in a comment.
    for path in [
        "../examples/math-package/src/index.ax",
        "../examples/ai-tools-package/src/index.ax",
    ] {
        let source = std::fs::read_to_string(path).expect("example package should be readable");
        let msg = compile_to_wat(&source, None)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_else(|| {
                panic!(
                    "{path} compiled. If the package examples have been repaired, remove them \
                     from KNOWN_UNCOMPILABLE_EXAMPLES in wat_validity.rs so they are validated"
                )
            });
        assert!(
            msg.contains("has no body"),
            "{path} should fail on the return type annotation, got: {msg}"
        );
    }
}
