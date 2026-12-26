//! Diagnostics carry the line the mistake is on.
//!
//! This file is RFC 0006's acceptance test, and before that change it could not
//! have existed: every one of the 52 type errors pushed a literal `0, 0`, and no
//! test in the repository read `CompileError::line` or `.column`. The value was
//! permanently zero, nothing depended on it, and so it stayed zero through five
//! releases.
//!
//! The tests are written as *positions in a known source*, not as "some line that
//! is not zero". A test asserting `line > 0` would pass if the compiler reported
//! the line of the previous statement, or the whole file, or anything else wrong
//! but non-zero. Each source below is laid out so the answer is a number that
//! only one implementation could produce.

use astrixa::error::CompileError;
use astrixa::pipeline::{compile_to_wat, CompileError_};

/// Every type error from compiling `source`.
///
/// `compile_to_wat` returns either one parse error or a `Vec` of type errors, so
/// the tests reach the type errors and the `Vec` is what they want. A parse error
/// here means the fixture itself is malformed, which would make the position
/// assertions below meaningless rather than merely failing.
fn type_errors(source: &str) -> Vec<CompileError> {
    match compile_to_wat(source, None).expect_err("this program should not compile") {
        CompileError_::Type(errors) => errors,
        CompileError_::Parse(error) => {
            panic!("the fixture should reach the type checker, not fail to parse: {error}")
        }

        CompileError_::Lowering(error) => {
            panic!("the fixture should reach the type checker, not fail lowering: {error}")
        }
        CompileError_::Codegen(error) => {
            panic!("the fixture should reach the type checker, not fail codegen: {error}")
        }
    }
}

/// Compile and return the single error, or fail saying what came back.
fn only_error(source: &str) -> CompileError {
    let errors = type_errors(source);
    assert_eq!(
        errors.len(),
        1,
        "expected exactly one error, got {}: {:?}",
        errors.len(),
        errors.iter().map(|e| e.to_string()).collect::<Vec<_>>()
    );
    errors.into_iter().next().expect("one error")
}

#[test]
fn a_type_error_reports_the_line_the_mistake_is_on() {
    // The mistake is `count + name` on line 6. Before RFC 0006 this reported 0.
    //
    // `name` is a bool rather than the string this fixture used to bind, because
    // a string *literal* can no longer be stored in a local at all - it is a
    // pointer and a length, and a local holds one value. That is a correct and
    // separately tested rule, and keeping it here would have made this test fail
    // for a reason its name does not mention. The subject of this file is where
    // an error is *reported*, and an `Int`/`Bool` mismatch is the smallest
    // disagreement between two operators' operand types that is not also the
    // subject of some other rule. (A float binding used to serve here and no
    // longer can: a float literal is itself refused as an initializer, which
    // would make this fixture report two errors for one mistake.)
    let error = only_error(
        "fn main {\n    let name = true\n    let count = 42\n    \
         let label = 7\n    println(label)\n    let total = count + name\n}\n",
    );

    assert_eq!(
        error.line, 6,
        "the `+` is on line 6 of that source, so the error should say 6. Got {}.",
        error.line
    );
}

#[test]
fn the_column_is_where_the_expression_starts_not_where_the_operator_is() {
    // Line 6 is `    let total = count + name`, so `count` begins at column 17 and
    // the `+` is at 23.
    //
    // The diagnostic says 17, and that is a decision rather than an accident. RFC
    // 0006 left this open — "should a span cover the whole expression or just the
    // operator?" — and settled on the whole expression, for the reason a reader
    // would want: squiggling `count + name` tells them which value is involved in
    // the mistake, where a squiggle on `+` alone tells them only that something
    // about the addition is wrong, and the message already says that.
    //
    // Written as a test because a reader checking the implementation would
    // reasonably expect 23, and would otherwise be looking for a bug.
    let error = only_error(
        "fn main {\n    let name = true\n    let count = 42\n    \
         let label = 7\n    println(label)\n    let total = count + name\n}\n",
    );

    assert_eq!(
        error.column, 17,
        "the expression `count + name` starts at column 17. Got {}.",
        error.column
    );
}

#[test]
fn two_errors_on_different_lines_report_different_lines() {
    // The case that made the old behaviour indefensible rather than merely
    // unhelpful: both errors used to say 0, so the two were indistinguishable
    // and a user had to bisect their own file to find the second one.
    let errors = type_errors(
        "fn main {\n    let a = 1\n    let b = a + \"x\"\n    let c = true\n    \
         let d = c + \"y\"\n}\n",
    );

    assert_eq!(errors.len(), 2, "expected two errors, got {}", errors.len());

    let mut lines: Vec<usize> = errors.iter().map(|e| e.line).collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        vec![3, 5],
        "the additions are on lines 3 and 5. Got {:?}.",
        lines
    );
    assert_ne!(
        lines[0], lines[1],
        "two errors on two lines must not collapse to the same line"
    );
}

#[test]
fn a_statement_level_error_reports_its_own_line() {
    // `break` outside a loop is one of the fifteen sites in `check_stmt`. It was
    // separate from the expression sites on purpose: leaving the statement ones
    // at line 0 would have fixed the expression errors and produced a fix that
    // could not be told apart from no fix by someone hitting one.
    let error = only_error("fn main {\n    let a = 1\n    break\n}\n");

    assert_eq!(
        error.line, 3,
        "the `break` is on line 3. Got {}.",
        error.line
    );
}

#[test]
fn an_error_inside_a_function_body_reports_that_body_not_the_call_site() {
    // The function is called from line 6, and the mistake is inside it on line
    // 3. A compiler that reported the call site would be reporting a line where
    // nothing is wrong, which is a different failure from reporting line 0 and
    // just as unhelpful.
    let error = only_error(
        "fn helper() {\n    let n = 10\n    let bad = n + \"x\"\n}\n\nfn main {\n    helper()\n}\n",
    );

    assert_eq!(
        error.line, 3,
        "the mistake is inside `helper` on line 3; the call is on line 6. Got {}.",
        error.line
    );
}

#[test]
fn an_unknown_record_type_reports_the_struct_that_named_it() {
    // `resolve_record_refs` is the one error site of 52 with no node in scope:
    // it is a deferred check, run once every declaration is known, by which time
    // the `struct` that named the type has been checked and is gone. RFC 0006
    // records it as an exception, and the span travels in the pending tuple
    // instead. This is the test that keeps the exception honest — it is the site
    // most likely to silently regress to line 0, because it is the one that does
    // not read a span off the node it is checking.
    // Two errors come back: the field's declared type does not match the `1` it
    // is given, and the name is not a declared type. The second is the one this
    // site reports, so it is selected by message rather than by position.
    let errors = type_errors(
        "struct Holder {\n    inner: Ghost\n}\n\nfn main {\n    let h = Holder { inner: 1 }\n}\n",
    );
    let error = errors
        .iter()
        .find(|e| e.message.contains("unknown type 'Ghost'"))
        .unwrap_or_else(|| {
            panic!(
                "the deferred record check should report the unknown type; got {:?}",
                errors.iter().map(|e| e.to_string()).collect::<Vec<_>>()
            )
        });

    // Line 1, where the `struct` keyword is, rather than line 2 where the field
    // is. The span carried in the pending tuple is the whole declaration, because
    // that is the node available at the push site — and a diagnostic pointing at
    // `struct Holder` is one a user can act on, where pointing at the single field
    // would suggest the declaration itself is fine.
    assert_eq!(
        error.line, 1,
        "the `struct` declaration begins on line 1. Got {}.",
        error.line
    );
}

#[test]
fn an_error_in_the_second_function_reports_the_second_function() {
    // Guards the offsets rather than the mechanism: a parser that accumulated
    // positions across functions, or reset them per file, would still pass every
    // single-error test above.
    //
    // `s` is a bool for the reason given in the first test: a string literal
    // cannot be bound to a local, and a float binding is itself refused as an
    // initializer. This fixture needs the *only* error to be the addition on
    // line 8.
    let error = only_error(
        "fn fine() {\n    println(1)\n}\n\nfn broken() {\n    let s = true\n    \
         let n = 5\n    let bad = n + s\n}\n\nfn main {\n    fine()\n}\n",
    );

    assert_eq!(
        error.line, 8,
        "the addition is on line 8 of that source, not line 3. Got {}.",
        error.line
    );
}
