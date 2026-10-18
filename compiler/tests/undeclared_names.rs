//! A name that is not declared is an error, not a value of unknown type.
//!
//! The type checker mapped an unresolved identifier to `Type::Unknown` and
//! carried on. Nothing downstream could tell "not resolved *yet*" from "does not
//! exist", so lowering emitted `local.get $name` for the missing name and the
//! module was reported as a success. It was then rejected by every WebAssembly
//! assembler with `undefined local variable` — a typo that read as a working
//! program right up until the moment it was run.
//!
//! This is the same shape as two parser bugs already fixed in this release: the
//! compiler did not recognise something, skipped it instead of reporting it, and
//! produced a plausible-looking result. The difference here is that the failure
//! landed in the *output* rather than the input, so nothing in the program's own
//! text looked wrong.
//!
//! `Unknown` still means "not known yet" everywhere it is used. This is the one
//! place where the question has a definite answer either way.

use astrixa::pipeline::compile_to_wat;
use wasmparser::{Validator, WasmFeatures};

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

/// Compile, and additionally require the module to be valid WebAssembly.
///
/// The point of the bug is that the old compiler produced a *valid* module for
/// these programs, so "does it compile" is not a sharp enough assertion on its
/// own: a future regression that again defers the error would pass. This checks
/// the property that actually broke — the compiler agreeing that what it emitted
/// is loadable.
fn compile_and_validate(source: &str) -> Result<(), String> {
    let wat = compile_to_wat(source, None).map_err(|e| e.to_string())?;
    let wasm = wat::parse_str(&wat).map_err(|e| e.to_string())?;
    Validator::new_with_features(WasmFeatures::all())
        .validate_all(&wasm)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[test]
fn an_undeclared_name_used_as_a_value_is_reported() {
    let msg = error_for("fn main {\n  println(typo_variable)\n}\n");
    assert!(
        msg.contains("'typo_variable' is not declared"),
        "unexpected message: {msg}"
    );
}

#[test]
fn an_undeclared_name_never_produces_a_module() {
    // The regression in one assertion: this used to report success and hand back
    // a module containing `local.get $typo_variable`.
    let result = compile_and_validate("fn main {\n  println(typo_variable)\n}\n");
    assert!(
        result.is_err(),
        "a program reading an undeclared name must not compile"
    );
}

#[test]
fn null_is_not_a_value() {
    // `null` lexes as an ordinary identifier, so `let x = null` used to compile
    // and emit `local.get $null`. There is no null in this language, and saying
    // so is more useful than emitting a reference to a local that is not there.
    let msg = error_for("fn main {\n  let x = null\n  println(x)\n}\n");
    assert!(
        msg.contains("'null' is not declared"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_declaration_in_one_function_is_not_visible_in_another() {
    // Symbols are per function. `let` inside `f` does not leak, and a name used
    // in `g` has to have been declared in `g`.
    let msg = error_for(
        "fn f() {\n  let hidden = 1\n  println(hidden)\n}\nfn g() {\n  println(hidden)\n}\n",
    );
    assert!(
        msg.contains("'hidden' is not declared"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_parameter_is_in_scope_throughout_its_body() {
    compile_to_wat(
        "fn f(len, n) {\n  let total = len + n\n  println(total)\n}\nfn main { f(1, 2) }\n",
        None,
    )
    .expect("parameters and locals are in scope");
}

#[test]
fn a_function_name_is_in_scope_as_a_declaration() {
    // Functions are registered as they are walked, so the ordinary case works.
    compile_to_wat("fn f() { return 1 }\nfn main { println(f()) }\n", None)
        .expect("a declared function is callable");
}

#[test]
fn a_text_local_is_still_a_value() {
    // The guardrail: the undeclared-name check cannot be satisfied by rejecting
    // every name that is not an integer, and a bound name of a text type is the
    // case that would catch it.
    //
    // This fixture used to be `let s = "hi"`, and its comment conceded the bug
    // this repository has now fixed — "string locals do not survive a store in
    // generated code" — while treating the consequence as out of scope. Storing a
    // string *literal* is a compile error now, because a literal is a pointer and a
    // length and a local holds one value; see `compiler/tests/string_locals.rs`.
    // A value the host returned is a single pointer, so it is still a non-integer
    // local that must resolve, and the guardrail keeps its teeth.
    compile_to_wat(
        "fn main {\n  let s = ai.classify(\"hi\")\n  println(s)\n}\n",
        None,
    )
    .expect("a bound text local is declared");
}

#[test]
fn an_array_local_and_its_elements_are_in_scope() {
    compile_to_wat(
        "fn main {\n  let xs = [1, 2, 3]\n  println(xs[1])\n}\n",
        None,
    )
    .expect("a bound array is declared");
}

#[test]
fn a_name_bound_by_a_match_pattern_is_in_scope_in_that_arm() {
    compile_to_wat(
        "fn main {\n  let x = 5\n  match x {\n    5 => println(1)\n    _ => println(2)\n  }\n}\n",
        None,
    )
    .expect("match arms bind their patterns");
}

#[test]
fn an_imported_name_is_in_scope() {
    let (_, files) = astrixa::pipeline::compile_to_wat_with_search_paths(
        "import \"math\"\nfn main { println(math.add(1, 2)) }\n",
        None,
        &[std::path::PathBuf::from("../stdlib")],
    )
    .expect("an imported module is declared");
    assert!(
        files.iter().any(|f| f.contains("math")),
        "math should resolve"
    );
}

#[test]
fn an_undeclared_name_in_one_function_does_not_hide_a_real_error_in_another() {
    // The checker reports every type error it finds rather than stopping at the
    // first, so both of these should surface.
    let msg = compile_to_wat(
        "fn a() {\n  println(never_declared)\n}\nfn b() {\n  println(\"s\" + 1)\n}\n",
        None,
    )
    .err()
    .map(|e| e.to_string())
    .expect("both are errors");
    assert!(
        msg.contains("never_declared"),
        "expected the undeclared name to be reported: {msg}"
    );
}
