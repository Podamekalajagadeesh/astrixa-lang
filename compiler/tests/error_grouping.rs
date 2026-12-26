//! Repeated diagnostics are grouped, and the grouping hides nothing.
//!
//! `tests/ai_test.ax` calls `ai.model` and `ai.infer` — neither a builtin — on
//! six lines each. The checker reports twelve errors for what is one mistake made
//! twelve times, and a user reading the compiler's output has to work out that
//! nine of the lines are the same sentence.
//!
//! Grouping, and not deduplication, is the whole design here. Dedupication would
//! show one error and drop the other five lines; the user would fix the first
//! call, rebuild, and be told about the second — which is the one thing a
//! compiler must not make a user do. A group names the lines it stands for, so
//! every place the mistake appears is still reported.
//!
//! `single_errors_are_untouched` is the test that keeps that honest: a message
//! occurring once must be byte-identical to what it was, or the grouping is
//! rewriting output for no reason and nothing downstream can depend on it.

use astrixa::error::group_by_message;
use astrixa::pipeline::{compile_to_wat, CompileError_};

/// Type errors from compiling `source`.
fn type_errors(source: &str) -> Vec<astrixa::error::CompileError> {
    match compile_to_wat(source, None).expect_err("this program should not compile") {
        CompileError_::Type(errors) => errors,
        CompileError_::Parse(error) => panic!("the fixture should reach the type checker: {error}"),
        CompileError_::Lowering(error) => {
            panic!("the fixture should reach the type checker (lowering): {error}")
        }
        CompileError_::Codegen(error) => {
            panic!("the fixture should reach the type checker (codegen): {error}")
        }
    }
}

/// A program that calls one missing function six times.
const SIX_CALLS: &str = "\
fn main {
    let a = ai.model(\"x\")
    let b = ai.model(\"x\")
    let c = ai.model(\"x\")
    let d = ai.model(\"x\")
    let e = ai.model(\"x\")
    let f = ai.model(\"x\")
}
";

#[test]
fn identical_messages_at_different_source_locations_remain_separate() {
    let errors = type_errors(SIX_CALLS);
    assert_eq!(errors.len(), 6);

    let groups = group_by_message(&errors);
    assert_eq!(
        groups.len(),
        6,
        "same message at different source locations must not collapse: {:?}",
        groups
            .iter()
            .map(|g| (g.first.line, g.first.column, g.count))
            .collect::<Vec<_>>()
    );
    assert!(groups.iter().all(|g| !g.is_repeated()));
    assert!(groups.iter().all(|g| g.continuation().is_empty()));
}

#[test]
fn exact_duplicate_diagnostic_same_primary_location_may_group() {
    let e1 = astrixa::error::CompileError::type_error("same", Some("a.ax".into()), 2, 3)
        .with_code("AX-TYP-TEST");
    let e2 = astrixa::error::CompileError::type_error("same", Some("a.ax".into()), 2, 3)
        .with_code("AX-TYP-TEST");
    let groups = group_by_message(&[e1, e2]);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].count, 2);
    assert_eq!(groups[0].first.line, 2);
    assert_eq!(groups[0].other_lines, vec![2]);
}

#[test]
fn synthetic_diagnostics_group_only_when_same_synthetic_identity() {
    let a1 =
        astrixa::error::CompileError::new(astrixa::error::ErrorKind::Other, "internal", None, 0, 0)
            .with_code("AX-GEN-INT");
    let a2 =
        astrixa::error::CompileError::new(astrixa::error::ErrorKind::Other, "internal", None, 0, 0)
            .with_code("AX-GEN-INT");
    let b =
        astrixa::error::CompileError::new(astrixa::error::ErrorKind::Other, "internal", None, 0, 0)
            .with_code("AX-GEN-OTHER");
    let groups = group_by_message(&[a1, a2, b]);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].count, 2);
    assert_eq!(groups[1].count, 1);
}

#[test]
fn single_errors_are_untouched() {
    // A program with one error, and one with two *different* errors. Neither
    // groups, and neither gets a continuation appended.
    let one = type_errors("fn main {\n    println(missing)\n}\n");
    assert_eq!(one.len(), 1);
    let groups = group_by_message(&one);
    assert_eq!(groups.len(), 1);
    assert!(!groups[0].is_repeated());
    assert_eq!(
        groups[0].continuation(),
        "",
        "a message that occurs once must produce an empty continuation, so the output is \
         byte-identical to what it was"
    );

    let two = type_errors("fn main {\n    let a = 1 + \"x\"\n    println(zzz)\n}\n");
    let groups = group_by_message(&two);
    assert!(
        groups.iter().all(|g| !g.is_repeated()),
        "two different messages are two groups, not one: {:?}",
        groups.iter().map(|g| &g.first.message).collect::<Vec<_>>()
    );
    assert!(groups.iter().all(|g| g.continuation().is_empty()));
}

#[test]
fn order_of_first_occurrence_is_preserved() {
    // A user reads the output top to bottom. Grouping must not reorder their
    // program's problems. With primary-location identity, same message at
    // different locations stays separate, but first-seen order is preserved.
    let errors = type_errors(
        "fn main {\n    let a = ai.model(\"x\")\n    let b = ai.infer(\"x\")\n    \
         let c = ai.model(\"x\")\n    let d = ai.infer(\"x\")\n}\n",
    );
    let groups = group_by_message(&errors);
    assert_eq!(groups.len(), 4);
    assert_eq!(groups[0].first.line, 2);
    assert_eq!(groups[1].first.line, 3);
    assert_eq!(groups[2].first.line, 4);
    assert_eq!(groups[3].first.line, 5);
    assert!(groups[0].first.message.contains("ai.model"));
    assert!(groups[1].first.message.contains("ai.infer"));
    assert!(groups[2].first.message.contains("ai.model"));
    assert!(groups[3].first.message.contains("ai.infer"));
    assert!(groups.iter().all(|g| !g.is_repeated()));
}
