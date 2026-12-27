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

    let msg = error_for("fn main {\n  let ok = string.contains(\"a\")\n  println(ok)\n}\n");
    assert!(
        msg.contains("'string.contains' expects 2 arguments, got 1"),
        "unexpected message: {msg}"
    );

    let msg = error_for("fn main {\n  let t = string.trim(\"a\", \"b\")\n  println(t)\n}\n");
    assert!(
        msg.contains("'string.trim' expects 1 argument, got 2"),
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
    accepts("fn main {\n  println(string.contains(\"abc\", \"b\"))\n}\n");
    accepts("fn main {\n  println(string.starts_with(\"abc\", \"a\"))\n}\n");
    accepts("fn main {\n  println(string.ends_with(\"abc\", \"c\"))\n}\n");
    accepts("fn main {\n  println(string.trim(\" abc \"))\n}\n");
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
fn a_declared_function_of_a_builtin_name_is_rejected() {
    // The check applies to a name with no declared function behind it, and to one
    // that has one. A local `print` type-checks against its own parameters, but
    // lowering still routes the call to the host import, so the declaration is
    // dead code and the module either does not assemble or does something other
    // than what was written. Refused here rather than in the assembler.
    let msg = error_for("fn print(a, b) {\n  println(a + b)\n}\nfn main {\n  print(1, 2)\n}\n");
    assert!(
        msg.contains("'print' collides with a builtin of the same name"),
        "unexpected message: {msg}"
    );

    // The declaration's arity is irrelevant once the name is taken by a builtin:
    // it is not the arity that is wrong, it is the name.
    let len = error_for("fn len(a: int, b: int) -> int {\n  return a + b\n}\nfn main() -> int {\n  return len(3, 4)\n}\n");
    assert!(
        len.contains("'len' collides with a builtin of the same name"),
        "unexpected message: {len}"
    );
}

#[test]
fn a_builtin_name_declared_but_never_called_is_allowed() {
    // `examples/math-package` declares `export fn abs/max/min` and calls none of
    // them: the module validates, and when it is imported the calls it *would*
    // receive arrive as `math.abs`. The collision is only a collision at a call
    // site, so a declaration with no call to it is left alone.
    accepts("fn abs(a) {\n  return a\n}\nfn main() {}\n");
}

/// The declared parameter count of a `$name` import, or `None` if it is absent.
fn import_arity(wat: &str, name: &str) -> Option<usize> {
    let needle = format!("(func ${name} (param");
    let line = wat.lines().find(|l| l.contains(&needle))?;
    let after = line.split(&needle).nth(1)?;
    Some(
        after
            .trim_start()
            .split(')')
            .next()?
            .split_whitespace()
            .count(),
    )
}

/// Compile, and require the module to be valid WebAssembly.
///
/// This is the oracle for "the call is handed what the import declares", and it is
/// a better one than counting operands in the generated text. An import declared
/// for two operands and handed one fails validation; the version of this test that
/// counted backwards through the WAT was both fragile and unnecessary, because
/// `wasmparser` already knows the arity of every call site and checks it.
///
/// The bug this file was written for produced a *valid* module in one case, so
/// validity alone is not the whole assertion either - the import arities are
/// checked separately below, against what the compiler's own text declares.
fn compiles_to_valid(source: &str) -> String {
    let wat =
        compile_to_wat(source, None).unwrap_or_else(|e| panic!("should compile:\n{source}\n\n{e}"));
    let wasm = wat::parse_str(&wat).unwrap_or_else(|e| panic!("should assemble:\n{wat}\n\n{e}"));
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .unwrap_or_else(|e| panic!("should be a valid module:\n{wat}\n\n{e}"));
    wat
}

#[test]
fn a_builtin_returning_text_and_a_literal_reach_the_host_the_same_way() {
    // The property RFC 0009 exists to establish, stated as an equality rather than
    // as two assertions: a literal and a value the host returned are the same
    // representation, so they lower to the same import.
    //
    // Before it, `println` chose between a two-operand and a one-operand import
    // from the argument's type, and a value typed `String` that was not a literal
    // supplied one operand to the two-operand one.
    let literal = compiles_to_valid("fn main {\n  println(\"a\")\n}\n");
    let from_host = compiles_to_valid("fn main {\n  let s = ai.classify(\"a\")\n  println(s)\n}\n");

    assert_eq!(
        import_arity(&literal, "println_text"),
        import_arity(&from_host, "println_text"),
        "a literal and a host string should reach the host identically:\n{literal}\n---\n{from_host}"
    );
}

#[test]
fn every_text_import_takes_one_pointer() {
    // The sixteen signatures in `generate_import` are written out by hand, and
    // nothing checked that the code lowering emits matches them. A literal is one
    // pointer and a host string is one pointer, so every text import is one
    // pointer - `string_eq` is the only one with two, because it compares two.
    for source in [
        "fn main {\n  print(\"a\")\n}\n",
        "fn main {\n  println(\"a\")\n}\n",
        "fn main {\n  println(ai.classify(\"a\"))\n}\n",
        "fn main {\n  println(ai.generate(\"a\"))\n}\n",
        "fn main {\n  println(keccak(\"a\"))\n}\n",
        "fn main {\n  println(sha256(\"a\"))\n}\n",
        "fn main {\n  println(hash(\"a\"))\n}\n",
        "fn main {\n  if \"a\" == \"a\" {\n    println(\"eq\")\n  }\n}\n",
        "fn main {\n  let s = \"a\"\n  println(s)\n}\n",
        "fn main {\n  panic(\"boom\")\n}\n",
    ] {
        let wat = compiles_to_valid(source);

        for import in [
            "print_text",
            "println_text",
            "ai_classify",
            "ai_generate",
            "keccak",
            "sha256",
            "hash",
            "panic",
        ] {
            if let Some(arity) = import_arity(&wat, import) {
                assert_eq!(
                    arity, 1,
                    "${import} should take one pointer, since text is one pointer \
                     now. It takes {arity}.\n\n{wat}"
                );
            }
        }
    }
}

#[test]
fn string_equality_takes_two_pointers() {
    // The one text import that is not arity one, because it has two operands to
    // compare rather than one value to read.
    let wat = compiles_to_valid("fn main {\n  if \"a\" == \"a\" {\n    println(\"eq\")\n  }\n}\n");
    assert_eq!(
        import_arity(&wat, "string_eq"),
        Some(2),
        "string_eq should take two pointers:\n{wat}"
    );
}
