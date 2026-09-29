//! A builtin called with the wrong number of arguments is an error.
//!
//! `StdlibFunction` has carried a `param_count` since the registry was written,
//! and nothing read it. Calls to declared functions were checked against their
//! own signatures; calls to builtins were not checked at all.
//!
//! What that produced depends on which arguments were passed, which is why it
//! survived so long. `print("a", 1)` lowers to a pointer, a length and the `1`,
//! against an import declared `(param i32 i32)` - one operand too many, so the
//! module failed WebAssembly validation and the mistake was visible, eventually,
//! as an error from an assembler. Give it two integers instead and the call
//! consumes the two most recent: the string's own pointer and length shift by
//! one, the types still line up, and the module validates. It reported success,
//! ran, and printed an empty line with the `1` discarded.
//!
//! So the failure was not reliably a failure. That is the shape worth naming: the
//! wrong answer was reachable and the right answer was not guaranteed to be
//! rejected.
//!
//! Nothing caught it because `wat_validity.rs` validates the examples rather than
//! the language, and no example printed two arguments. It is also why
//! `examples/wip/package_usage_example.ax` is listed as uncompilable partly for
//! "`print`s with several arguments" - which was never an error, only a wrong
//! transcript. It is listed for calling `factorial`, which is a real error.

use astrixa::pipeline::compile_to_wat;

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

fn accepts(source: &str) {
    compile_to_wat(source, None).unwrap_or_else(|e| panic!("{e}\nfor:\n{source}"));
}

#[test]
fn print_with_two_arguments_is_rejected() {
    // The regression in one assertion. This used to compile, validate, and print
    // nothing at all.
    let msg = error_for("fn main {\n  print(\"a\", 1)\n}\n");
    assert!(
        msg.contains("'print' expects 1 argument, got 2"),
        "unexpected message: {msg}"
    );
}

#[test]
fn the_operand_count_is_what_makes_the_difference() {
    // Both of these are the same mistake. The first is caught by WebAssembly
    // validation, the second is not caught at all, which is the reason this test
    // asserts on the error rather than on the module.
    let one = error_for("fn main {\n  println(\"a\", 1)\n}\n");
    assert!(one.contains("got 2"), "unexpected message: {one}");

    let two = error_for("fn main {\n  println(1, 2)\n}\n");
    assert!(two.contains("got 2"), "unexpected message: {two}");
}

#[test]
fn too_few_arguments_is_also_an_error() {
    // The other direction. `print()` pushed no operands at all against an import
    // declared with two.
    let msg = error_for("fn main {\n  print()\n}\n");
    assert!(
        msg.contains("'print' expects 1 argument, got 0"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_builtin_with_several_parameters_is_measured_in_its_own_terms() {
    let msg = error_for("fn main {\n  println(pow(2))\n}\n");
    assert!(
        msg.contains("'pow' expects 2 arguments, got 1"),
        "unexpected message: {msg}"
    );

    let msg = error_for("fn main {\n  println(min(1, 2, 3))\n}\n");
    assert!(
        msg.contains("'min' expects 2 arguments, got 3"),
        "unexpected message: {msg}"
    );
}

#[test]
fn panic_takes_one_message() {
    // `panic` is a statement rather than a call, so the parser reads its message
    // and stops at the comma. It is rejected a stage earlier than the builtins
    // above, and this says so rather than pretending one check covers both.
    let msg = error_for("fn main {\n  panic(\"a\", \"b\")\n}\n");
    assert!(
        msg.contains("Expected ')' after panic message"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_qualified_builtin_is_checked_too() {
    // A separate path in the checker: the import resolver has already rewritten
    // an imported call to its qualified name, so `ai.classify` never reaches the
    // arm that checks bare names.
    let msg = error_for("fn main {\n  let r = ai.classify(\"a\", \"b\")\n  println(r)\n}\n");
    assert!(
        msg.contains("'ai.classify' expects 1 argument, got 2"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_correct_number_of_arguments_still_compiles() {
    // The counterpart to every rejection above. Without these, a checker that
    // rejected all builtin calls would pass this file.
    accepts("fn main {\n  print(\"a\")\n}\n");
    accepts("fn main {\n  println(1)\n}\n");
    accepts("fn main {\n  println(pow(2, 8))\n}\n");
    accepts("fn main {\n  let r = ai.classify(\"a\")\n  println(r)\n}\n");
    accepts("fn main {\n  let s = web3.sign(\"a\")\n  println(s)\n}\n");
    accepts("fn main {\n  panic(\"boom\")\n}\n");
}

#[test]
fn a_string_builtin_takes_one_argument_not_two() {
    // A string reaches the host as a `(ptr, len)` pair, so the import is declared
    // with two machine parameters. `param_count` is the count in source, and this
    // is the case that tells the two apart - if the registry held machine counts,
    // this would demand two arguments and reject every correct call.
    assert_eq!(astrixa::stdlib::builtin_arity("print"), Some(1));
    assert_eq!(astrixa::stdlib::builtin_arity("println"), Some(1));
    assert_eq!(astrixa::stdlib::builtin_arity("web3.sign"), Some(1));
    assert_eq!(astrixa::stdlib::builtin_arity("web3.verify"), Some(2));
    assert_eq!(astrixa::stdlib::builtin_arity("fs.write"), Some(2));
    assert_eq!(astrixa::stdlib::builtin_arity("web3.wallet"), Some(0));
}

#[test]
fn a_declared_function_shadows_a_builtin_of_the_same_name() {
    // The check applies to a name with no declared function behind it. A local
    // `print` is a function, and is measured against its own parameters - a
    // program that defines its own must not be rejected for the builtin's arity.
    accepts("fn print(a, b) {\n  println(a + b)\n}\nfn main {\n  print(1, 2)\n}\n");
}

#[test]
fn a_builtin_returning_text_is_still_typed_as_text() {
    // The arity check reports an error and changes nothing else. A builtin that
    // returns a host string must still be typed as one, or `println` picks the
    // two-value import for a single pointer and the module fails validation.
    let wat = compile_to_wat(
        "fn main {\n  let s = ai.classify(\"a\")\n  println(s)\n}\n",
        None,
    )
    .expect("compiles");
    assert!(
        wat.contains("println_cstr"),
        "a host string should print through the single-value import:\n{wat}"
    );
}

#[test]
fn one_argument_reaches_the_host_as_a_pointer_and_a_length() {
    // The property the bug broke, asserted on the output rather than on the
    // absence of an error. `print("a")` must hand the host exactly the two
    // operands the import is declared with, or the runtime reads the wrong
    // memory - which is how two arguments produced a valid module that printed
    // an empty line.
    let wat = compile_to_wat("fn main {\n  print(\"a\")\n}\n", None).expect("compiles");
    assert!(
        wat.contains("(import \"env\" \"print_str\" (func $print (param i32 i32)))"),
        "expected the two-parameter import:\n{wat}"
    );

    let call = wat
        .lines()
        .find(|l| l.contains("call $print"))
        .expect("a call is emitted");
    assert_eq!(call.trim(), "call $print");
}
