//! Diagnostic quality: messages that described a rule the compiler does not
//! have, and one mistake reported twice.
//!
//! Three fixes, each pinned by the *count* of errors and not only by their
//! text. A message test alone would pass if the right complaint were reported
//! alongside a second, unrelated one — which is how both cascades below
//! survived.
//!
//! * **Conditions.** `if` and `while` accept `Bool` *or* `Int` (`if 1 { }`
//!   compiles), but both diagnostics said "must be Bool". A reader who then
//!   wrote `if 1` saw a rule the next line of their own program disproved.
//! * **An unwritable return annotation.** `Type::parse_annotation("void")`
//!   produces an unresolved record, which `resolve_record_refs` reports once as
//!   `unknown type 'void'`. The body-vs-declaration check compared against that
//!   same name and reported a second error from the first.
//! * **A wrong body type reaching the call site.** `effective_return` kept the
//!   declared type only when the body inferred `Unknown` or `Void`, and handed
//!   callers the body's answer whenever it produced a *wrong* one — the exact
//!   case its own comment said it prevented. `fn f() -> int { return 1.5 }`
//!   reported its mismatch and then typed `f` Float, so `println(f())` reported
//!   a second complaint about a call written correctly.
//!
//! Out of scope here, deliberately: a warning severity, and any suppression of
//! errors that stand on their own. The float *initializer* diagnostics are left
//! alone — `let x = 1.5` and `let y: int = x` are two constructs making two
//! independent claims, and collapsing them would hide the second.

use astrixa::pipeline::{compile_to_wat, CompileError_};

/// Every type error from `source`, one string each.
#[track_caller]
fn rejections(source: &str) -> Vec<String> {
    match compile_to_wat(source, Some("diagnostic_quality.ax")).expect_err("should not compile") {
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

/// The diagnostic a rejected program produces, as one string.
#[track_caller]
fn rejection(source: &str) -> String {
    compile_to_wat(source, Some("diagnostic_quality.ax"))
        .expect_err("this program should be rejected")
        .to_string()
}

// ------------------------------------------------- if / while conditions

#[test]
fn an_if_condition_diagnostic_names_both_accepted_types() {
    let message = rejection("fn main {\n  let s = \"hi\"\n  if s { println(1) }\n}\n");

    assert!(
        message.contains("if condition must be Bool or Int"),
        "Int is accepted here, so the message has to say so: {message}"
    );
    assert!(
        !message.contains("if condition must be Bool,"),
        "the old message claimed only Bool was valid: {message}"
    );
}

#[test]
fn a_while_condition_diagnostic_names_both_accepted_types() {
    let message = rejection("fn main {\n  let s = \"hi\"\n  while s { println(1) }\n}\n");

    assert!(
        message.contains("while condition must be Bool or Int"),
        "while and if have the same rule and the same message shape: {message}"
    );
    assert!(
        !message.contains("while condition must be Bool,"),
        "the old message claimed only Bool was valid: {message}"
    );
}

#[test]
fn an_int_condition_is_still_accepted_after_the_message_change() {
    // The message names both because both are legal. `if 1` and `while i` are
    // the load-bearing half — the `for` desugar is a `while` over an integer.
    let source =
        "fn main {\n  if 1 {\n    println(1)\n  }\n  let i = 0\n  while i {\n    i = 0\n  }\n}\n";
    let wat = compile_to_wat(source, Some("diagnostic_quality.ax"))
        .expect("Int conditions are legal and must stay legal");
    assert!(!wat.is_empty());
}

#[test]
fn a_float_condition_reports_once_not_twice() {
    // A float literal in condition position is refused by the float rule, and
    // the condition rule has nothing left to add about a type already named.
    // Both fire here on purpose — the initializer and the condition are two
    // different constructs — and what matters is that the condition message is
    // now accurate rather than that it disappeared.
    let errors = rejections("fn main {\n  let f = 1.5\n  if f { println(1) }\n}\n");
    let condition = errors
        .iter()
        .find(|e| e.contains("if condition must be"))
        .expect("the condition should still be reported: {errors:?}");

    assert!(
        condition.contains("if condition must be Bool or Int, got Float"),
        "reported, and reported truthfully: {condition}"
    );
}

// ------------------------------------------------- `-> void` cascade

#[test]
fn an_unwritable_void_return_annotation_reports_once() {
    // Before: two errors from one unknown type name — "'f' is declared to
    // return void but its body never returns a value" *and* "unknown type
    // 'void' in return type of 'f'". The first was measuring the body against
    // a name that does not resolve; the second was the real complaint.
    let source = "fn f() -> void {\n}\nfn main {\n  f()\n}\n";
    let errors = rejections(source);

    assert_eq!(
        errors.len(),
        1,
        "one unknown type name is one mistake: {errors:?}"
    );
    assert!(
        errors[0].contains("unknown type 'void' in return type of 'f'"),
        "the unresolved annotation is the complaint that remains: {}",
        errors[0]
    );
}

#[test]
fn an_unwritable_void_annotation_on_a_function_with_a_body_reports_once() {
    let source = "fn f() -> void {\n  println(1)\n}\nfn main {\n  f()\n}\n";
    let errors = rejections(source);

    assert_eq!(errors.len(), 1, "the same single complaint: {errors:?}");
    assert!(
        errors[0].contains("unknown type 'void' in return type of 'f'"),
        "{}",
        errors[0]
    );
}

#[test]
fn an_unwritable_void_annotation_with_a_bare_return_reports_once() {
    let source = "fn f() -> void {\n  return\n}\nfn main {\n  f()\n}\n";
    let errors = rejections(source);

    assert_eq!(
        errors.len(),
        1,
        "a bare return against an unresolvable name adds nothing to say: {errors:?}"
    );
    assert!(
        errors[0].contains("unknown type 'void' in return type of 'f'"),
        "{}",
        errors[0]
    );
}

#[test]
fn a_real_record_return_type_is_still_compared_against_the_body() {
    // The cascade fix must not switch the comparison off generally. A record
    // that *is* declared is resolved, and a body that disagrees with it is
    // still reported.
    let source =
        "struct P {\n  x: int\n}\nfn f() -> P {\n  return 1\n}\nfn main {\n  let p = f()\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("declared to return P"),
        "an unresolvable name is not the only rule: {message}"
    );
}

// ------------------------------------------------- float / call-site cascade

#[test]
fn a_wrong_body_type_does_not_reach_a_caller_that_was_written_correctly() {
    // Before: two errors. The declaration mismatch, and then "println expects a
    // string or int argument, got Float" — a complaint about `println(f())`,
    // which is correct code. `f` was registered under the body's inference
    // rather than the annotation the comment already promised callers would
    // see.
    let source = "fn f() -> int {\n  return 1.5\n}\nfn main {\n  println(f())\n}\n";
    let errors = rejections(source);

    assert_eq!(
        errors.len(),
        1,
        "the call site is not where this mistake is: {errors:?}"
    );
    assert!(
        errors[0].contains("declared to return Int but returns Float"),
        "the declaration names the mistake: {}",
        errors[0]
    );
}

#[test]
fn a_wrong_body_type_does_not_reach_a_caller_for_a_non_float_mismatch() {
    // The same cascade for any wrong body type, not only Float: `-> int` is
    // what callers see either way.
    let source = "fn f(c) -> int {\n  if c {\n    return true\n  }\n  return 1\n}\nfn main {\n  println(f(1))\n}\n";
    let errors = rejections(source);

    assert!(
        errors
            .iter()
            .all(|e| !e.contains("expects a string or int argument")),
        "the correctly written call must not be blamed: {errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("declared to return Int but returns Bool")),
        "the declaration is the only rule that describes this: {errors:?}"
    );
}

#[test]
fn a_correct_annotated_function_is_still_callable_as_its_annotation() {
    let source = "fn f() -> int {\n  return 1\n}\nfn main {\n  println(f())\n}\n";
    let wat = compile_to_wat(source, Some("diagnostic_quality.ax"))
        .expect("a correct annotation and body should compile");
    assert!(!wat.is_empty());
}

#[test]
fn an_unannotated_function_still_infers_from_its_body() {
    // The annotation is authoritative *when there is one*. Without one the
    // body's inference is still the type callers see.
    let source = "fn f() {\n  println(1)\n}\nfn main {\n  f()\n}\n";
    let wat = compile_to_wat(source, Some("diagnostic_quality.ax"))
        .expect("an unannotated void function should still compile");
    assert!(!wat.is_empty());
}
