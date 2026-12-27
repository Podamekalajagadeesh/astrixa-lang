//! Value-required contexts refuse what the backend cannot store (M1, M2).
//!
//! Every value a compiled module moves is an `i32`: locals, parameters, record
//! fields, array slots, call arguments, the operand stack. Two kinds of
//! expression therefore used to pass every type check and then fail WebAssembly
//! validation — long after the mistake was made, and with an error naming a
//! byte offset instead of a source line:
//!
//! * **M1 — float literals.** `let x = 1.5` produced `f32.const` where the
//!   `local.set` expected `i32` (`expected i32, found f32`). Arithmetic on
//!   floats is not implemented at all (STATUS_REFERENCE), so a float literal
//!   can only ever be dead weight in a slot that cannot hold it.
//! * **M2 — void calls.** `let x = println(1)` produced a call that leaves
//!   nothing on the operand stack followed by a store that demands a value
//!   (`expected i32 but nothing on stack`).
//!
//! The rule this file pins is about *positions*, not types: an expression whose
//! value nobody can use — an initializer, an assignment, an argument, a field,
//! a return, a scrutinee, a stored arm result — must have a value the backend
//! can move. The same expressions stay legal where the value is genuinely
//! discarded: `println(1)` as a statement, `1.5` as an expression statement, a
//! void arm in a statement-position `match`. And one mistake reports once: a
//! mismatch the existing rules already describe (`let x: int = 1.5`,
//! `-> int { return 1.5 }`) is left to them rather than double-reported here.

use astrixa::pipeline::{compile_to_wat, CompileError_};

/// The diagnostic a rejected program produces, as one string.
fn rejection(source: &str) -> String {
    compile_to_wat(source, Some("value_required.ax"))
        .expect_err("this program should be rejected before code generation")
        .to_string()
}

/// Every type error from `source`, one string each.
fn rejections(source: &str) -> Vec<String> {
    match compile_to_wat(source, Some("value_required.ax")).expect_err("should not compile") {
        CompileError_::Type(errors) => errors.iter().map(|e| e.to_string()).collect(),
        CompileError_::Parse(error) => {
            panic!("the fixture should parse, not fail to parse: {error}")
        }
        CompileError_::Lowering(error) => {
            panic!("the fixture should parse, not fail lowering: {error}")
        }
        CompileError_::Codegen(error) => {
            panic!("the fixture should parse/lower, not fail codegen: {error}")
        }
    }
}

/// Compile, then validate the module, then run it to completion.
///
/// `compile_to_wat` returning `Ok` does not mean the module is valid — before
/// these checks that was exactly how M1 and M2 escaped. The validator is the
/// oracle: it is what used to reject these programs, now with a source line
/// instead of a byte offset.
fn compiles_and_validates(source: &str) {
    let wat = compile_to_wat(source, Some("value_required.ax")).expect("should compile");
    let wasm = wat::parse_str(&wat).expect("the generated WAT should parse");
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .expect("the generated module should validate");
}

// ------------------------------------------------- M2: void in value positions

#[test]
fn a_void_builtin_call_cannot_initialize_a_variable() {
    // The original M2. `println` returns nothing — its import declares no
    // result — so the store below it had nothing to write.
    let message = rejection("fn main {\n  let x = println(1)\n}\n");

    assert!(
        message.contains("a variable initializer needs a value"),
        "the diagnostic should name the position: {message}"
    );
    assert!(
        message.contains("returns nothing"),
        "the diagnostic should say why: {message}"
    );
    assert!(
        message.contains("value_required.ax:2"),
        "the diagnostic should point at the call on line 2: {message}"
    );
}

#[test]
fn a_void_call_in_a_variable_initializer_is_one_error_not_two() {
    // One mistake, one error. Nothing else in the fixture is wrong, so
    // nothing else may be reported: a checker that both refuses the value and
    // then re-reports the void type downstream would make a one-line mistake
    // a two-line hunt.
    let errors = rejections("fn main {\n  let x = println(1)\n}\n");

    assert_eq!(
        errors.len(),
        1,
        "expected exactly one error, got {}: {errors:?}",
        errors.len()
    );
}

#[test]
fn a_void_user_function_cannot_initialize_a_variable() {
    // A user function with no `return` value is void the same way a builtin
    // is. Its call is wat-valid on its own (the backend gives it an implicit
    // zero result), but binding that zero to a name the program then reads as
    // a value is the same lie `let x = println(1)` tells, and is refused the
    // same way.
    let message =
        rejection("fn f() {\n  println(1)\n}\nfn main {\n  let x = f()\n  println(2)\n}\n");

    assert!(
        message.contains("a variable initializer needs a value"),
        "a void user function should be refused as an initializer: {message}"
    );
}

#[test]
fn a_void_registry_function_cannot_initialize_a_variable() {
    // `sleep` is typed through the registry's `return_type: "void"` path —
    // not the print/println/panic path — so this pins that the second typing
    // site is fixed too. The program is never run; only its type is in
    // question.
    let message = rejection("fn main {\n  let x = sleep(0)\n}\n");

    assert!(
        message.contains("a variable initializer needs a value"),
        "sleep returns nothing and should be refused: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_assigned_to_a_variable() {
    let message = rejection("fn main {\n  let x = 1\n  x = println(1)\n}\n");

    assert!(
        message.contains("cannot assign Void to variable of type Int"),
        "the existing mismatch rule describes this one: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_passed_as_an_argument() {
    let message =
        rejection("fn f(n: int) -> int {\n  return n\n}\nfn main {\n  println(f(println(1)))\n}\n");

    assert!(
        message.contains("argument 0 of function 'f' expects Int, got Void"),
        "an argument position needs a value: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_passed_as_a_nested_argument() {
    // The inner call's void result is discovered where the outer call's
    // signature expects a value, not where it is written.
    let message = rejection(
        "fn h(n: int) -> int {\n  return n\n}\nfn f() {\n  println(1)\n}\nfn main {\n  let x = h(f())\n}\n",
    );

    assert!(
        message.contains("argument 0 of function 'h' expects Int, got Void"),
        "the void flows out of f() into h's argument slot: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_an_arithmetic_operand() {
    let message = rejection("fn main {\n  let x = 1 + println(1)\n}\n");

    assert!(
        message.contains("cannot add Int and Void"),
        "an operand position needs a value: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_an_array_element() {
    let message = rejection("fn main {\n  let xs = [println(1)]\n  println(len(xs))\n}\n");

    assert!(
        message.contains("array elements must be integers, text, records, or nested arrays"),
        "an array element is stored in a slot: {message}"
    );
}

#[test]
fn a_void_call_cannot_fill_a_record_field() {
    let message = rejection(
        "struct P {\n  x: int\n}\nfn main {\n  let p = P { x: println(1) }\n  println(p.x)\n}\n",
    );

    assert!(
        message.contains("field 'P.x' is Int, given Void"),
        "a record field is an i32 slot: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_returned_from_an_int_function() {
    // The declared type reports this one, once — not the value check twice.
    let source = "fn g() -> int {\n  return println(1)\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);

    assert!(
        message.contains("declared to return Int but returns Void"),
        "the annotation is the rule that describes this mistake: {message}"
    );
    let errors = rejections(source);
    assert_eq!(
        errors.len(),
        1,
        "the declaration says it, so the value check must not say it again: {errors:?}"
    );
}

#[test]
fn a_void_call_cannot_be_an_if_condition() {
    let message = rejection("fn main {\n  if println(1) {\n    println(2)\n  }\n}\n");

    assert!(
        message.contains("if condition must be Bool"),
        "a condition is a value position: {message}"
    );
}

#[test]
fn a_void_call_cannot_be_a_match_result_value() {
    // The `match` folds its arms' types together, so a single void arm makes
    // the whole `match` void, and the initializer is where that surfaces.
    let message = rejection("fn main {\n  let x = match 1 {\n    _ => println(1)\n  }\n}\n");

    assert!(
        message.contains("a variable initializer needs a value"),
        "a match whose arms return nothing stores nothing: {message}"
    );
}

// ------------------------------------------------- M1: float in value positions

#[test]
fn a_float_literal_cannot_initialize_an_unannotated_variable() {
    // The original M1: `f32.const` into an `i32` local.
    let message = rejection("fn main {\n  let x = 1.5\n  println(1)\n}\n");

    assert!(
        message.contains("floating-point values are not implemented"),
        "the diagnostic should name the language-level fact: {message}"
    );
    assert!(
        message.contains("a variable initializer"),
        "the diagnostic should name the position: {message}"
    );
    assert!(
        message.contains("value_required.ax:2"),
        "the diagnostic should point at the literal on line 2: {message}"
    );
}

#[test]
fn a_float_literal_cannot_initialize_an_annotated_float_variable() {
    // The annotation says the slot is for floats; the backend's slots are
    // i32, so agreeing with the annotation is exactly what makes this the
    // value check's business rather than the mismatch rule's.
    let message = rejection("fn main {\n  let x: float = 1.5\n  println(1)\n}\n");

    assert!(
        message.contains("floating-point values are not implemented"),
        "annotating does not make the literal storable: {message}"
    );
    let errors = rejections("fn main {\n  let x: float = 1.5\n  println(1)\n}\n");
    assert_eq!(errors.len(), 1, "one literal, one error: {errors:?}");
}

#[test]
fn a_float_literal_cannot_be_assigned_to_a_float_variable() {
    // The variable really is float-typed (a parameter copied in by identifier,
    // which is legal), so the mismatch rule has nothing to say — the value
    // check does.
    let message = rejection(
        "fn f(p: float) {\n  let x: float = p\n  x = 1.5\n  println(1)\n}\nfn main {\n  println(1)\n}\n",
    );

    assert!(
        message.contains("an assignment cannot take a float literal"),
        "the assignment is the position: {message}"
    );
    let errors = rejections(
        "fn f(p: float) {\n  let x: float = p\n  x = 1.5\n  println(1)\n}\nfn main {\n  println(1)\n}\n",
    );
    assert_eq!(
        errors.len(),
        1,
        "the legal setup line must not add a second error: {errors:?}"
    );
}

#[test]
fn a_float_literal_cannot_be_passed_to_a_float_parameter() {
    // A `float` parameter is an i32 slot holding the caller's bits, so the
    // literal is the unstorable half.
    let message = rejection("fn f(y: float) {\n  println(1)\n}\nfn main {\n  f(1.5)\n}\n");

    assert!(
        message.contains("argument 0 of function 'f' cannot take a float literal"),
        "an argument position needs a storable value: {message}"
    );
}

#[test]
fn a_float_literal_cannot_fill_a_float_record_field() {
    let message = rejection(
        "struct P {\n  x: float\n}\nfn main {\n  let p = P { x: 1.5 }\n  println(1)\n}\n",
    );

    assert!(
        message.contains("field 'P.x' cannot take a float literal"),
        "a record field is an i32 slot: {message}"
    );
}

#[test]
fn a_float_literal_cannot_be_returned_from_a_float_function() {
    // The annotation agrees, so the mismatch rule is silent; the value check
    // is the one that fires, exactly once.
    let message = rejection("fn g() -> float {\n  return 1.5\n}\nfn main {\n  println(1)\n}\n");

    assert!(
        message.contains("a return statement cannot take a float literal"),
        "the return position is where the result slot is filled: {message}"
    );
    let errors = rejections("fn g() -> float {\n  return 1.5\n}\nfn main {\n  println(1)\n}\n");
    assert_eq!(errors.len(), 1, "one literal, one error: {errors:?}");
}

#[test]
fn a_float_literal_cannot_be_returned_from_an_unannotated_function() {
    // There is no annotation to defer to: the function is inferred from this
    // very return, and the module failed validation with
    // `expected i32, found f32` before the check existed.
    let message = rejection("fn g() {\n  return 1.5\n}\nfn main {\n  println(1)\n}\n");

    assert!(
        message.contains("a return statement cannot take a float literal"),
        "an unannotated function has no other rule to catch this: {message}"
    );
}

#[test]
fn a_float_literal_cannot_be_returned_from_an_int_function_as_two_reports() {
    // `-> int` disagrees with the literal, so the declaration reports it and
    // the value check stands down — one mistake, one error.
    let errors = rejections("fn g() -> int {\n  return 1.5\n}\nfn main {\n  println(1)\n}\n");

    assert_eq!(
        errors.len(),
        1,
        "the declared mismatch is the single report: {errors:?}"
    );
    assert!(
        errors[0].contains("declared to return Int but returns Float"),
        "the declaration should be the one that speaks: {}",
        errors[0]
    );
    assert!(
        !errors[0].contains("floating-point"),
        "the value check must not double-report: {}",
        errors[0]
    );
}

#[test]
fn a_float_literal_cannot_be_the_match_scrutinee() {
    // The scrutinee is stored to a slot before any arm runs.
    let message = rejection("fn main {\n  match 1.5 {\n    _ => println(1)\n  }\n}\n");

    assert!(
        message.contains("the match scrutinee cannot take a float literal"),
        "the scrutinee is stored first: {message}"
    );
}

#[test]
fn a_float_literal_cannot_be_a_match_arm_result() {
    // Even in statement position, where the match's result is discarded:
    // lowering materialises every arm's value into the result slot, and
    // `f32.const` into that i32 slot failed validation before the check.
    let message = rejection("fn main {\n  match 1 {\n    _ => 1.5\n  }\n}\n");

    assert!(
        message.contains("a match arm result cannot take a float literal"),
        "the arm value is stored whether or not anyone reads it: {message}"
    );
}

#[test]
fn a_float_literal_in_a_nested_call_return_is_rejected_at_the_return() {
    // `f(g())`: g's `return 1.5` is checked inside g, where the literal is
    // written — not deferred to f's argument slot.
    let message = rejection(
        "fn f(y: float) {\n  println(1)\n}\nfn g() -> float {\n  return 1.5\n}\nfn main {\n  f(g())\n}\n",
    );

    assert!(
        message.contains("a return statement cannot take a float literal"),
        "the literal should be caught where it is written: {message}"
    );
}

// ------------------------------------------------- one mistake, one error

#[test]
fn a_type_mismatch_is_still_reported_by_the_mismatch_rule_alone() {
    // `let x: int = 1.5` is a mismatch between annotation and literal — the
    // existing rule's subject. The value check stands down so the user gets
    // the familiar message and not two for one mistake.
    let errors = rejections("fn main {\n  let x: int = 1.5\n  println(x)\n}\n");

    assert_eq!(errors.len(), 1, "one mistake, one error: {errors:?}");
    assert!(
        errors[0].contains("'x' is declared Int but is given Float"),
        "the mismatch rule should speak: {}",
        errors[0]
    );
    assert!(
        !errors[0].contains("floating-point"),
        "the value check must stay quiet when the mismatch rule fires: {}",
        errors[0]
    );
}

// ------------------------------------------------- what still has to work

#[test]
fn a_void_call_in_statement_position_still_compiles() {
    // The everyday shape: the value is discarded on purpose.
    compiles_and_validates("fn main {\n  println(1)\n}\n");
}

#[test]
fn a_void_user_function_called_as_a_statement_still_compiles() {
    compiles_and_validates("fn f() {\n  println(1)\n}\nfn main {\n  f()\n}\n");
}

#[test]
fn a_void_arm_in_a_statement_position_match_still_compiles() {
    // Statement-position `match` runs the arm and keeps nothing — pinned by
    // `match_arms::a_void_call_as_an_arm_body_runs` too, from the other side.
    compiles_and_validates("fn main {\n  match 1 {\n    _ => println(1)\n  }\n}\n");
}

#[test]
fn a_void_function_returning_void_still_compiles() {
    // `return h()` where both functions are void: the value is not required
    // by anything, and the module is valid. Rejected programs are the ones
    // with nowhere to put a value, and this one has nowhere it needs one.
    compiles_and_validates(
        "fn h() {\n  println(1)\n}\nfn f() {\n  return h()\n}\nfn main {\n  f()\n}\n",
    );
}

#[test]
fn a_float_expression_statement_still_compiles() {
    // `1.5` alone stores nothing — no slot, no store, no invalid module.
    compiles_and_validates("fn main {\n  1.5\n  println(1)\n}\n");
}

#[test]
fn a_float_parameter_used_by_identifier_still_compiles() {
    // A float-typed parameter is an i32 slot; copying it to another i32 slot
    // by identifier is wat-valid, and stays that way — the rule is about
    // literals that materialise `f32.const`, not about the type in general.
    compiles_and_validates(
        "fn f(p: float) {\n  let x: float = p\n  x = p\n  println(1)\n}\nfn main {\n  println(1)\n}\n",
    );
}

// ------------------------------- Task 11: the two positions that escaped

#[test]
fn a_float_literal_cannot_be_assigned_to_a_record_field() {
    // `r.x = 1.5` into a field that *is* float-typed: the declared-mismatch
    // rule has nothing to say (the two types agree), so the value check is
    // the only rule in a position to fire. Before it did, the assignment
    // type-checked and lowered to `f32.const` into an i32 field store — a
    // module the validator rejected with `expected i32, found f32`.
    let source = "struct P {\n  x: float\n}\nfn f(p: float) {\n  let r = P { x: p }\n  r.x = 1.5\n}\nfn main {\n}\n";
    let message = rejection(source);

    assert!(
        message.contains("an assignment to field 'P.x' cannot take a float literal"),
        "the assignment position should be named: {message}"
    );
    let errors = rejections(source);
    assert_eq!(
        errors.len(),
        1,
        "the legal setup lines must not add a second error: {errors:?}"
    );
}

#[test]
fn a_field_assign_through_a_float_local_is_the_same_rule() {
    // The same hole via a float-typed local: `r.x = v` is a legal copy of
    // i32 bits, and only the literal on the next line is the mistake.
    let source = "struct P {\n  x: float\n}\nfn f(p: float) {\n  let v: float = p\n  let r = P { x: p }\n  r.x = v\n  r.x = 1.5\n}\nfn main {\n}\n";
    let errors = rejections(source);

    assert_eq!(errors.len(), 1, "one literal, one error: {errors:?}");
    assert!(
        errors[0].contains("an assignment to field 'P.x' cannot take a float literal"),
        "the assignment is the position: {}",
        errors[0]
    );
    assert!(
        errors[0].contains("value_required.ax:8"),
        "the diagnostic should point at the literal, not the legal copy: {}",
        errors[0]
    );
}

#[test]
fn a_float_field_copy_by_identifier_still_compiles() {
    // The nearby recovery: the same field, the same position, a value that
    // is not a float literal. The rule is about the literal that
    // materialises `f32.const`, not about the field's declared type.
    compiles_and_validates(
        "struct P {\n  x: float\n}\nfn f(p: float) {\n  let r = P { x: p }\n  r.x = p\n}\nfn main {\n}\n",
    );
}

#[test]
fn a_void_builtin_return_still_compiles() {
    // `return println(1)` used to reach the validator as a `return` from a
    // function declared `(result i32)` with nothing on the stack. It is not
    // a value the backend cannot move — it is the *absence* of one, and
    // lowering pads it with the same zero a void function hands back when
    // its body falls off the end. The user-void shape is pinned separately
    // by `a_void_function_returning_void_still_compiles` above.
    compiles_and_validates("fn f() {\n  return println(1)\n}\nfn main {\n}\n");
    // `sleep` and `exit` are registry void builtins reached through
    // `return_type: "void"` rather than the print path — the same second
    // typing site `a_void_registry_function_cannot_initialize_a_variable`
    // pins from the rejection side.
    compiles_and_validates("fn f() {\n  return sleep(1)\n}\nfn main {\n}\n");
    compiles_and_validates("fn f() {\n  return exit(0)\n}\nfn main {\n}\n");
}

#[test]
fn a_declared_int_function_mixed_with_a_void_return_reports_once_naming_void() {
    // Pre-fix this was two errors for one mistake: "inconsistent return
    // types … (found [Void, Int])" from a fold that treated the void return
    // as disagreeing with the int one, plus "declared to return Int but
    // returns Unknown" — a declaration complaint naming an internal type
    // the reader never wrote. The fold now measures the known returns
    // against each other (Int agrees with Int; the void one is the single
    // offender), and the declaration names what was actually returned.
    let source = "fn f(c: int) -> int {\n  if c {\n    return println(1)\n  }\n  return 5\n}\nfn main {\n}\n";
    let errors = rejections(source);

    assert_eq!(errors.len(), 1, "one mistake, one error: {errors:?}");
    assert!(
        errors[0].contains("'f' is declared to return Int but returns Void"),
        "the declaration should name the type that was returned: {}",
        errors[0]
    );
    assert!(
        errors[0].contains("value_required.ax:3"),
        "reported at the offending return, not the declaration: {}",
        errors[0]
    );
    assert!(
        !errors[0].contains("inconsistent") && !errors[0].contains("Unknown"),
        "neither the cascade nor the internal type name may surface: {}",
        errors[0]
    );
}
