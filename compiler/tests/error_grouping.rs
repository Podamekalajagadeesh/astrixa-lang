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
fn a_repeated_message_becomes_one_group_naming_every_line() {
    let errors = type_errors(SIX_CALLS);
    assert_eq!(
        errors.len(),
        6,
        "the fixture should produce one error per call, or the test is measuring nothing. \
         Got {}: {:?}",
        errors.len(),
        errors.iter().map(|e| e.to_string()).collect::<Vec<_>>()
    );

    let groups = group_by_message(&errors);
    assert_eq!(
        groups.len(),
        1,
        "six copies of one message is one group. Got {}.",
        groups.len()
    );

    let group = &groups[0];
    assert_eq!(group.count, 6, "the group counts every occurrence");
    assert!(group.is_repeated());
    assert_eq!(
        group.first.line, 2,
        "the group is reported at the first occurrence"
    );
    assert_eq!(
        group.other_lines,
        vec![3, 4, 5, 6, 7],
        "the other five lines are all named, which is the difference from deduplication"
    );
}

#[test]
fn the_continuation_names_the_lines_and_nothing_is_dropped() {
    let errors = type_errors(SIX_CALLS);
    let group = &group_by_message(&errors)[0];
    let continuation = group.continuation();

    for line in 3..=7 {
        assert!(
            continuation.contains(&format!("{line}")),
            "line {line} must appear in {continuation:?} — a group that does not name every \
             line is deduplication with better manners"
        );
    }

    assert!(
        !continuation.contains(" 2,") && !continuation.contains(": 2,"),
        "the first occurrence is the reported one and should not be repeated in the \
         continuation: {continuation:?}"
    );
}

#[test]
fn grouping_loses_no_line_at_all() {
    // The property that matters most, stated directly: every line that produced an
    // error is reachable from a group's message. A user who reads the compiler's
    // output must be able to account for all of it.
    let errors = type_errors(SIX_CALLS);
    let rendered: String = group_by_message(&errors)
        .iter()
        .map(|g| {
            let mut text = g.first.to_string();
            text.push_str(&g.continuation());
            text
        })
        .collect::<Vec<_>>()
        .join("\n");

    for error in &errors {
        assert!(
            rendered.contains(&error.message),
            "the rendered output must contain every error's message"
        );
    }

    // And the group accounts for all six lines between them: the first is the
    // reported one, the continuation names the rest. Counted rather than
    // substring-matched, because a line number is a short string and `1` is inside
    // `10`.
    let group = &group_by_message(&errors)[0];
    let accounted = 1 + group.other_lines.len();
    assert_eq!(
        accounted, 6,
        "the reported occurrence plus the named lines must cover all six, or a line has \
         gone missing: {rendered}"
    );
    assert_eq!(
        group
            .other_lines
            .iter()
            .collect::<std::collections::BTreeSet<_>>(),
        [3, 4, 5, 6, 7]
            .iter()
            .collect::<std::collections::BTreeSet<_>>(),
        "every remaining line is named exactly once"
    );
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
    // program's problems — a grouping that sorted by message would put every
    // `ai.infer` error before every `ai.model` one, which is a different list
    // from the one the checker produced.
    let errors = type_errors(
        "fn main {\n    let a = ai.model(\"x\")\n    let b = ai.infer(\"x\")\n    \
         let c = ai.model(\"x\")\n    let d = ai.infer(\"x\")\n}\n",
    );
    let groups = group_by_message(&errors);
    assert_eq!(groups.len(), 2);
    assert!(
        groups[0].first.message.contains("ai.model"),
        "the first group is the first error reported"
    );
    assert!(
        groups[1].first.message.contains("ai.infer"),
        "the second group is the second error reported"
    );
}
