//! RFC 0011 §4.3 — `try`/`catch` parses, and is rejected at type-check time.
//!
//! Control transfer into `catch` has never happened: lowering branches past
//! the catch body when the try body completes, and a panic inside the try body
//! traps with no handler to transfer to. A program that compiled was a program
//! a reader believed worked, so Option A makes the compiler say what
//! `docs/intro.md` and `docs/STATUS_REFERENCE.md` already say in prose — at the
//! line where the construct was written.
//!
//! The parser is deliberately untouched: `try` and `catch` stay keywords in
//! the grammar, which is what makes removing this diagnostic later a change
//! that cannot silently turn `try` into an identifier. So this file pins both
//! halves of that arrangement — the settled wording of the rejection, and the
//! syntax errors that malformed `try`/`catch` still produces — plus the
//! proof-by-example that nothing else in the checker moved: ordinary
//! statements compile, and `panic` keeps its own diagnostic.

use astrixa::error::{CompileError, ErrorKind};
use astrixa::pipeline::{compile_to_wat, CompileError_};

/// The two strings §4.3 settles verbatim. A test asserting a substring would
/// pass against a reworded diagnostic; these are the words the RFC states.
const REJECTION: &str = "try/catch cannot be used: control transfer into `catch` is unimplemented";
const HELP: &str = "the catch body is unreachable on every path; see RFC 0011, §4.3";

/// Every type error from compiling `source`.
///
/// A parse error here means the fixture itself is malformed, which would make
/// a test about the typechecker's wording assert the wrong phase instead.
#[track_caller]
fn type_errors(source: &str) -> Vec<CompileError> {
    match compile_to_wat(source, Some("try_catch_rejection.ax")).expect_err("should not compile") {
        CompileError_::Type(errors) => errors,
        CompileError_::Parse(error) => {
            panic!("the fixture should reach the type checker, not fail to parse: {error}")
        }
        CompileError_::Lowering(error) => {
            panic!("the fixture should reach type checker, not fail lowering: {error}")
        }
        CompileError_::Codegen(error) => {
            panic!("the fixture should reach type checker, not fail codegen: {error}")
        }
    }
}

/// The single type error a fixture is written to produce.
#[track_caller]
fn only_type_error(source: &str) -> CompileError {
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

/// The error a malformed fixture produces before the typechecker is reached.
#[track_caller]
fn parse_error(source: &str) -> CompileError {
    match compile_to_wat(source, Some("try_catch_rejection.ax")).expect_err("should not compile") {
        CompileError_::Parse(error) => error,
        CompileError_::Lowering(error) => panic!("expected parse error, got lowering: {error}"),
        CompileError_::Codegen(error) => panic!("expected parse error, got codegen: {error}"),
        CompileError_::Type(errors) => panic!(
            "the fixture should fail to parse, and instead reached the type checker: {:?}",
            errors.iter().map(|e| e.to_string()).collect::<Vec<_>>()
        ),
    }
}

// ------------------------------------------- the settled wording, both spellings

#[test]
fn catch_with_a_parameter_is_rejected_at_the_try_with_the_settled_wording() {
    // The `catch(e)` spelling — the one with the variable the checker used to
    // register as a String. The position is the try: the fixture puts `try` on
    // line 2 column 3 and the `catch` two lines below, so a diagnostic reported
    // at the catch or at the brace could not produce these numbers. Exactly one
    // error — the refusal is the whole story this program needs, with no
    // cascade from the bodies it now does not deserve.
    let source = "fn main {\n  try {\n    println(1)\n  } catch(e) {\n    println(e)\n  }\n}\n";
    let error = only_type_error(source);
    assert!(
        matches!(error.kind, ErrorKind::TypeError),
        "§4.3 settles the kind: TypeError, got {:?} ({error})",
        error.kind
    );
    assert_eq!(error.message, REJECTION, "settled message, stated verbatim");
    assert_eq!(
        error.help.as_deref(),
        Some(HELP),
        "the help line naming this RFC"
    );
    assert_eq!(
        (error.line, error.column),
        (2, 3),
        "reported at the `try`, not the `catch` or the closing brace"
    );
}

#[test]
fn catch_without_a_parameter_is_rejected_at_the_try_with_the_settled_wording() {
    // The bare `catch {` spelling — one rejection test per spelling, §4.3 says,
    // because a check written against one spelling's AST could miss the other.
    // The AST is the same node either way, and this is what pins that.
    let source = "fn main {\n  try {\n    println(1)\n  } catch {\n    println(2)\n  }\n}\n";
    let error = only_type_error(source);
    assert!(matches!(error.kind, ErrorKind::TypeError));
    assert_eq!(error.message, REJECTION);
    assert_eq!(error.help.as_deref(), Some(HELP));
    assert_eq!((error.line, error.column), (2, 3));
}

#[test]
fn a_try_inside_an_annotated_function_is_rejected_before_anything_else_about_it() {
    // The shape the old credit tests used: a try body that returns on every
    // path, in a function whose annotation it would otherwise satisfy. The
    // rejection is what a reader gets — one error, not a negotiated outcome
    // between the refusal and the return-path rules.
    let source =
        "fn f(n: int) -> int {\n  try {\n    return n\n  } catch(e) {\n    println(e)\n  }\n}\n";
    let error = only_type_error(source);
    assert_eq!(error.message, REJECTION);
    assert_eq!((error.line, error.column), (2, 3));
}

// ------------------------------------------- the parser keeps both keywords

#[test]
fn try_is_still_a_keyword_and_cannot_be_used_as_a_name() {
    // The arrangement §4.3 rests on, in its testable form: because the
    // diagnostic lives in the typechecker, `try` never stops being a keyword.
    // If a later change removed Option A by deleting the syntax instead,
    // `let try = 1` would compile — and this would fail first.
    let error = parse_error("fn main {\n  let try = 1\n}\n");
    assert!(
        matches!(error.kind, ErrorKind::SyntaxError),
        "a keyword cannot be a variable name: {error}"
    );
    assert_eq!(
        error.message, "Expected variable name after 'let'",
        "`try` is consumed as the keyword, so the `let` has no name"
    );
}

#[test]
fn a_try_without_a_catch_is_still_a_syntax_error() {
    // Malformed `try` never reaches the typechecker's rejection — the grammar
    // still demands `catch`, and says so with the message it always used. The
    // two phases stay in their own lanes: parse errors for missing syntax,
    // TypeError for syntax that parses and cannot work.
    let error = parse_error("fn main {\n  try {\n    println(1)\n  }\n}\n");
    assert!(matches!(error.kind, ErrorKind::SyntaxError));
    assert_eq!(error.message, "Expected 'catch' after try block");
}

#[test]
fn an_unparenthesised_catch_is_still_a_syntax_error() {
    // `catch e {` — the spelling `docs/language/errors.md` sketches. It never
    // parsed, and the rejection did not change that: the parser wants `catch(`
    // or `catch {`, and names the brace it wanted.
    let error =
        parse_error("fn main {\n  try {\n    println(1)\n  } catch e {\n    println(2)\n  }\n}\n");
    assert!(matches!(error.kind, ErrorKind::SyntaxError));
    assert_eq!(error.message, "Expected '{' after catch");
}

#[test]
fn a_malformed_try_inside_an_annotated_function_is_a_syntax_error_not_a_rejection() {
    // Phase order, pinned: the parse of the whole file fails before any
    // typechecking runs, so a malformed construct reports its missing token —
    // never the §4.3 rejection, which belongs to constructs that parsed.
    let error = parse_error("fn f() -> int {\n  try {\n    return 1\n  }\n}\n");
    assert!(matches!(error.kind, ErrorKind::SyntaxError));
    assert_eq!(error.message, "Expected 'catch' after try block");
}

// ------------------------------------------- everything else is where it was

#[test]
fn ordinary_statements_are_unaffected_by_the_rejection() {
    // The rejection is one arm of one statement match. A program with no
    // `try` compiles exactly as before — the control that the checker's
    // ordinary work (conditions, assignments, calls, returns) did not move.
    let source = "fn add(a, b) {\n  return a + b\n}\n\
                  fn main {\n  let x = 0\n  while x < 3 {\n    x = x + 1\n  }\n  \
                  if x == 3 {\n    println(add(x, 1))\n  }\n}\n";
    assert!(
        compile_to_wat(source, Some("try_catch_rejection.ax")).is_ok(),
        "a program with no try/catch should be untouched by §4.3"
    );
}

#[test]
fn panic_keeps_its_own_diagnostic_and_still_compiles() {
    // `panic` is the construct that *does* terminate, and it is the nearest
    // neighbour of the arm this task changed: same statement match, its own
    // message, its own rule. Both halves hold — a string panic compiles to the
    // same lowering, and a non-string one is still refused by the check that
    // has always refused it.
    assert!(
        compile_to_wat(
            "fn main {\n  panic(\"boom\")\n}\n",
            Some("try_catch_rejection.ax")
        )
        .is_ok(),
        "panic with a string message is unchanged"
    );

    let error = only_type_error("fn main {\n  panic(1)\n}\n");
    assert_eq!(
        error.message, "panic() requires a string message, got Int",
        "the neighbouring diagnostic is untouched: {error}"
    );
}
