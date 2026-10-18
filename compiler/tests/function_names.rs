//! A function name is not a value.
//!
//! `fn main { helper }` — naming a function without calling it — compiled,
//! reported "Parsing successful", and emitted
//!
//! ```text
//! undefined local variable "$helper"
//! ```
//!
//! The type checker registered a function's name in its symbol table as the
//! function's return type, which is what makes `f` resolvable as an expression at
//! all, and then returned that type for a bare read of the name. Lowering emitted
//! `local.get $helper` for a local that does not exist, and the compiler reported
//! success.
//!
//! The error named a local rather than the line that caused it, and it arrived
//! from an assembler rather than from the compiler, so the mistake read as a
//! codegen fault. Two of the twenty-seven programs in `tests/` hit it.
//!
//! The rule being pinned is that a function has no value in this language — there
//! are no first-class functions, so a bare name cannot mean anything else — and
//! that a local may shadow a function without being mistaken for one.

use astrixa::pipeline::compile_to_wat;

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

fn accepts(source: &str) {
    compile_to_wat(source, None).unwrap_or_else(|e| panic!("{e}\n--- source ---\n{source}"));
}

#[test]
fn a_function_named_without_being_called_is_an_error() {
    // The bug, as a diagnostic. The message has to say what to write instead,
    // because the overwhelmingly likely cause is a forgotten pair of
    // parentheses rather than an intent to use the function as a value.
    let msg = error_for("fn helper { println(1) }\nfn main {\n  helper\n}\n");
    assert!(
        msg.contains("'helper' is a function, not a value"),
        "unexpected message: {msg}"
    );
    assert!(
        msg.contains("write 'helper()' to call it"),
        "the message should say what to write instead: {msg}"
    );
}

#[test]
fn the_error_names_the_function_and_not_a_local() {
    // The complaint used to be about an undefined *local*, which is a downstream
    // symptom and reads as a codegen fault. Asserting the wording is cheap and it
    // is the part a user acts on.
    let msg = error_for("fn helper { println(1) }\nfn main {\n  helper\n}\n");
    assert!(
        !msg.contains("undefined local variable"),
        "the error should not be about a local: {msg}"
    );
}

#[test]
fn a_function_named_in_an_expression_position_is_an_error() {
    // The same mistake away from statement position. `println(helper)` is not a
    // call to a void function either, and it used to reach lowering too.
    let msg = error_for("fn helper { println(1) }\nfn main {\n  println(helper)\n}\n");
    assert!(
        msg.contains("'helper' is a function, not a value"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_call_with_parentheses_is_still_a_call() {
    // The counterpart, so the check cannot be satisfied by rejecting every use of
    // a function's name.
    accepts("fn helper { return 1 }\nfn main { println(helper()) }\n");
    accepts("fn helper(a, b) { return a + b }\nfn main { println(helper(1, 2)) }\n");
    accepts("fn helper { return 1 }\nfn main { let x = helper()\n println(x) }\n");
}

#[test]
fn a_function_named_but_never_called_is_not_an_error() {
    // A declaration is a declaration. The check is about *reading* a function's
    // name, and a file may legitimately define something it does not call — the
    // `lib` template exports three functions and calls none of them.
    accepts("fn helper { return 1 }\nfn main { println(2) }\n");
    accepts("export fn helper { return 1 }\n");
}

#[test]
fn a_local_may_shadow_a_function() {
    // The case a type comparison cannot decide. `fn f { return 1 }` and
    // `let f = 42` are both `Int`, so an implementation that told a local from a
    // function by comparing types rejected the local — which is how the first
    // version of this fix was wrong.
    accepts("fn f { return 1 }\nfn main {\n  let f = 42\n  println(f)\n}\n");
    // The non-Int case, and the reason the check cannot be "reject anything that
    // is not an integer". This used to bind a string *literal*, which is no longer
    // possible: a literal is a pointer and a length and a local holds one value.
    // A value the host returned is one pointer, so it is both non-Int and
    // storable, which is exactly what this test needs to be about.
    accepts("fn f { return 1 }\nfn main {\n  let f = ai.classify(\"a\")\n  println(f)\n}\n");
    accepts("fn f { return 1 }\nfn main {\n  let f = 42\n  let g = f + 1\n  println(g)\n}\n");
}

#[test]
fn a_local_shadowing_a_function_can_still_call_the_function() {
    // Both names are usable: `f` reads the local and `f()` calls the function.
    // The shadowing hides the value, not the declaration.
    accepts("fn f { return 1 }\nfn main {\n  let f = 42\n  println(f)\n  println(f())\n}\n");
}

#[test]
fn a_parameter_may_shadow_a_function() {
    // Parameters are locals too, and are the more likely shadow in practice.
    accepts("fn f { return 1 }\nfn g(f) {\n  println(f)\n}\nfn main { g(7) }\n");
}

#[test]
fn a_function_name_is_not_a_string_or_a_number() {
    // The mistake someone makes when a function *is* meant to be called but the
    // argument list was left off an expression that wants a value.
    let msg = error_for("fn helper { return 1 }\nfn main {\n  let x = helper\n  println(x)\n}\n");
    assert!(
        msg.contains("'helper' is a function, not a value"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_builtin_named_bare_is_still_an_undeclared_name() {
    // The check is about declared *functions*, not about every name. A builtin
    // reached without a call is not a local either, and the honest message is the
    // one about an undeclared name rather than a misleading one about a function.
    let msg = error_for("fn main {\n  println\n}\n");
    assert!(
        msg.contains("'println' is not declared"),
        "unexpected message: {msg}"
    );
}
