//! Task 11: what an `Unknown` — a value already reported for its own sake —
//! must *not* cause afterwards.
//!
//! `Type::Unknown` is the checker's way of saying "this value has no type I
//! can stand behind, and whoever is reading has already been told why". Every
//! rule that folds types together is supposed to treat it as silence rather
//! than as a participant, because the alternative is one mistake reported as
//! a cascade: a second complaint about the same `zz`, an "inconsistent types"
//! that is only an echo of the first error, or — worst — a whole function
//! rejected because the author happened to write the broken `return` first.
//!
//! Each test below pins one way that silence used to be misread. The
//! pre-fix behaviours were, in order: every error inside a `return`
//! expression reported twice (the fold re-walked the body); a `match` whose
//! first arm was broken reporting "inconsistent types in match arms" against
//! the correct arms; a function whose first `return` was broken reporting
//! "inconsistent return types … (found [Unknown, Int])" *and* the same error
//! again through the duplicate walk — three diagnostics for one typo; and
//! `&&` treating an `Unknown` operand as a wrong-typed one, where `==`
//! already knew better. The last test pins the other direction: a declared
//! return type whose body's only return is broken stays quiet about the
//! declaration, because the `zz` diagnostic is the whole story.

use astrixa::pipeline::{compile_to_wat, CompileError_};

/// Every type error from `source`, as `line:column: message`.
fn type_errors(source: &str) -> Vec<String> {
    match compile_to_wat(source, Some("unknown_escape_paths.ax")) {
        Err(CompileError_::Type(errors)) => errors
            .into_iter()
            .map(|e| format!("{}:{}: {}", e.line, e.column, e.message))
            .collect(),
        Ok(_) => Vec::new(),
        Err(CompileError_::Parse(error)) => {
            panic!(
                "the fixture should parse, not fail to parse: {}",
                error.message
            )
        }
        Err(CompileError_::Lowering(error)) => panic!("unexpected lowering error: {error}"),
        Err(CompileError_::Codegen(error)) => panic!("unexpected codegen error: {error}"),
    }
}

#[test]
fn an_error_inside_a_return_is_reported_once() {
    // The fold that inferred a function's return type used to check every
    // `return` expression a second time, after the body walk had already
    // checked it — so `'zz' is not declared` appeared twice for one name,
    // in the same place. One walk, one check, one diagnostic.
    let unannotated = "fn f() {\n  return zz\n}\n";
    let errors = type_errors(unannotated);
    assert_eq!(
        errors.len(),
        1,
        "one undeclared name, one error: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);

    // Annotated functions collected through the same second walk, so they
    // doubled the same way.
    let annotated = "fn f() -> int {\n  return zz\n}\n";
    let errors = type_errors(annotated);
    assert_eq!(
        errors.len(),
        1,
        "the annotation changes nothing about the duplication: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn a_broken_first_match_arm_does_not_make_the_rest_look_inconsistent() {
    // The fold measured every arm against the *first* arm's type. A first
    // arm that was already reported — `Unknown` — agreed with nothing, so
    // the correct second arm was "inconsistent" with it:
    // `match 1 { 1 => zz, _ => 2 }` was two errors.
    let source = "fn main {\n  let x = match 1 {\n    1 => zz\n    _ => 2\n  }\n  println(x)\n}\n";
    let errors = type_errors(source);

    assert_eq!(
        errors.len(),
        1,
        "the broken arm is the only mistake here: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn a_broken_last_match_arm_reports_the_same_one_error() {
    // The same arms written in the other order were *already* one error,
    // because the first arm's known type was the reference. The answer must
    // not depend on which order the author wrote their branches in.
    let source = "fn main {\n  let x = match 1 {\n    1 => 2\n    _ => zz\n  }\n  println(x)\n}\n";
    let errors = type_errors(source);

    assert_eq!(
        errors.len(),
        1,
        "one broken arm, one error, either way round: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn a_broken_first_return_does_not_make_the_other_returns_look_inconsistent() {
    // The same first-is-the-reference shape in return-type inference. A
    // broken first `return` made the fold report "inconsistent return types
    // … (found [Unknown, Int])" against the correct second return — on top
    // of the duplicate `'zz'` diagnostic, three errors for one typo. The
    // reference is now the first return whose type is *known*, and an
    // unannotated function whose returns are all either Unknown or in
    // agreement has nothing further to say.
    let source = "fn f(c: int) {\n  if c {\n    return zz\n  }\n  return 5\n}\n";
    let errors = type_errors(source);

    assert_eq!(
        errors.len(),
        1,
        "the typo is the only mistake here: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn a_broken_last_return_reports_the_same_one_error() {
    // The other order was already one error from the fold's point of view —
    // but two from the duplicate walk. Both halves of the fix are pinned by
    // the pair of tests.
    let source = "fn f(c: int) {\n  if c {\n    return 5\n  }\n  return zz\n}\n";
    let errors = type_errors(source);

    assert_eq!(
        errors.len(),
        1,
        "one broken return, one error, either way round: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn a_broken_return_does_not_make_the_known_returns_look_inconsistent() {
    // A known String return and a broken one: the known type is the
    // reference, the Unknown is silence, and an unannotated function has no
    // declaration to compare against. Pre-fix this was the duplicate walk's
    // two `'zz'` errors plus "inconsistent return types … (found
    // [Unknown, String])" — three diagnostics for one typo.
    let source = "fn f(c: int) {\n  if c {\n    return zz\n  }\n  return \"a\"\n}\n";
    let errors = type_errors(source);

    assert_eq!(errors.len(), 1, "one typo, one error: {errors:?}");
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn an_unknown_operand_is_not_reported_twice_by_a_logical_operator() {
    // `zz && true` reported the undeclared name *and* "'&&' expects Bool
    // operands; the left side is Unknown" — the second error adding nothing
    // the first had not said. Every other operator in the checker already
    // skipped an Unknown operand; `&&` and `||` now do too.
    let source = "fn main {\n  if zz && true {\n    println(1)\n  }\n}\n";
    let errors = type_errors(source);

    assert_eq!(
        errors.len(),
        1,
        "the undeclared name is the whole story: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
    assert!(
        !errors[0].contains("Bool operands"),
        "the operand rule must stay quiet about an already-reported value: {}",
        errors[0]
    );
}

#[test]
fn an_unknown_operand_is_reported_once_by_equality_too() {
    // The nearby recovery, kept as a control: `zz == 1` was already one
    // error before this task, and `&&` was fixed to agree with it rather
    // than the other way round.
    let source = "fn main {\n  if zz == 1 {\n    println(1)\n  }\n}\n";
    let errors = type_errors(source);

    assert_eq!(errors.len(), 1, "one error, as before: {errors:?}");
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
}

#[test]
fn a_declared_function_with_a_broken_return_stays_quiet_about_the_declaration() {
    // `-> int { return zz }`: the name is undeclared, its type is Unknown,
    // and the declared-return comparison skips a comparison either of whose
    // sides is Unknown — the typo is the only mistake, and "declared to
    // return Int but returns Unknown" would put an internal name in front
    // of a reader who wrote `zz`. One diagnostic, and it is the one about
    // `zz`.
    let source = "fn f() -> int {\n  return zz\n}\n";
    let errors = type_errors(source);

    assert_eq!(
        errors.len(),
        1,
        "the declaration adds nothing the typo has not said: {errors:?}"
    );
    assert!(errors[0].contains("'zz' is not declared"), "{}", errors[0]);
    assert!(
        !errors[0].contains("declared to return"),
        "the declaration stays quiet when the return it would compare is unknown: {}",
        errors[0]
    );
}
