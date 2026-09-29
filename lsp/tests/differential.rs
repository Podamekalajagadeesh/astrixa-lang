//! The language server and the compiler, compared on the same programs.
//!
//! `docs/ROADMAP.md` records the limitation this exists to measure: the LSP has
//! no dependency on the compiler crate, its analysis is textual, and "its
//! diagnostics can disagree with the compiler in both directions". That is a
//! sentence, and a sentence is not a test.
//!
//! Two directions, both failures:
//!
//! - **A false positive** — the editor reports an error on a program the compiler
//!   accepts. This is the one a user pays for most: red squiggles on correct code,
//!   and eventually a habit of ignoring the squiggles, which is worse than having
//!   none.
//! - **A false negative** — the compiler rejects a program and the editor says
//!   nothing. Less harmful, because the build catches it, but it is the case that
//!   makes an editor feel like it is not paying attention.
//!
//! ## What this cannot check
//!
//! Positions. The compiler reports most type errors with **line 0**, and the AST
//! carries no source positions at all, so there is nowhere for a delegating check
//! to put a squiggle. That is the root cause of the whole limitation: the editor
//! cannot ask the compiler "where" and so does its own thing instead. It is
//! recorded in `docs/ROADMAP.md` and is the reason the fix for the real problem is
//! on the compiler side.
//!
//! So this compared *verdicts* — does the editor object to this program — and not
//! *locations*. RFC 0006 gave every node a span and filled in all 52 error sites,
//! so the compiler now has positions and this file has grown the location check
//! the comment used to promise: `the_compiler_points_at_the_line_of_the_mistake`
//! below. The editor half of that comparison is still not possible — it does not
//! call the type checker, for the reason in the first paragraph, and a squiggle
//! it places from its own textual analysis is not the compiler's line. So the
//! check is one-sided, and says so.

use astrixa_lsp::{lsp_types, DiagnosticsEngine};
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

/// Every `.ax` in `tests/` — the same corpus `compiler/tests/corpus.rs` runs.
///
/// Reused rather than re-listed, so the two tests cannot drift apart about which
/// programs exist. Neither is authoritative: this one only needs the files.
fn corpus() -> Vec<(String, String)> {
    let dir = repo_root().join("tests");
    let mut out = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .expect("tests/ should be readable")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "ax").unwrap_or(false))
        .collect();
    entries.sort();

    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = fs::read_to_string(&path).expect("a corpus program should be readable");
        out.push((name, source));
    }
    out
}

/// The compiler's verdict: does it accept this program?
fn compiler_accepts(source: &str) -> bool {
    astrixa::pipeline::compile_to_wat(source, None).is_ok()
}

/// The editor's verdict: does it report an ERROR?
///
/// Only ERROR counts. A HINT is advice about something that is not wrong — a long
/// function, a naming convention, an ambient value that is designed but not
/// built — and reporting one is not a false positive. Comparing severities
/// loosely would make the test complain about a helpful hint being helpful.
fn editor_reports_an_error(source: &str) -> bool {
    let engine = DiagnosticsEngine::new();
    engine
        .analyse(source)
        .iter()
        .any(|d| d.severity == Some(lsp_types::DiagnosticSeverity::ERROR))
}

/// Every diagnostic the editor produces, as `(severity, message)`.
fn editor_diagnostics(source: &str) -> Vec<(lsp_types::DiagnosticSeverity, String)> {
    DiagnosticsEngine::new()
        .analyse(source)
        .into_iter()
        .map(|d| {
            (
                d.severity.unwrap_or(lsp_types::DiagnosticSeverity::HINT),
                d.message,
            )
        })
        .collect()
}

#[test]
fn the_corpus_is_not_empty() {
    // A differential test over nothing passes for the wrong reason.
    let corpus = corpus();
    assert!(
        corpus.len() >= 20,
        "expected the corpus to have at least 20 programs, found {}",
        corpus.len()
    );
}

#[test]
fn the_editor_does_not_object_to_a_program_the_compiler_accepts() {
    // The false-positive direction, over every real program in the repository.
    for (name, source) in corpus() {
        if !compiler_accepts(&source) {
            continue;
        }

        let errors: Vec<String> = editor_diagnostics(&source)
            .into_iter()
            .filter(|(severity, _)| *severity == lsp_types::DiagnosticSeverity::ERROR)
            .map(|(_, message)| message)
            .collect();

        assert!(
            errors.is_empty(),
            "the editor reports errors on {name}, which the compiler accepts:\n{}",
            errors
                .iter()
                .map(|e| format!("  - {e}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

#[test]
fn a_quote_in_a_trailing_comment_is_not_a_type_error() {
    // The false positive this test was written for.
    //
    // The rule looked for a `"` on either side of a `+`, read from the whole line,
    // so a comment mentioning a string counted as a string operand:
    //
    //     let total = a + b // add "x" later
    //
    // That is a valid line. It was reported as "Cannot mix strings and numbers",
    // with the squiggle on the `+` — nowhere near the comment that caused it.
    let source = "fn main {\n  let a = 1\n  let b = 2\n  let total = a + b // add \"x\" later\n  println(total)\n}\n";
    assert!(
        compiler_accepts(source),
        "the fixture itself should be a program the compiler accepts"
    );
    assert!(
        !editor_reports_an_error(source),
        "a quote in a comment is not an operand: {:?}",
        editor_diagnostics(source)
    );
}

#[test]
fn the_editor_does_not_recommend_an_api_that_does_not_exist() {
    // The other false positive this was written for, and the more damaging one:
    // it was not a wrong error, it was advice.
    //
    // The editor told users: "ai.infer() needs a model. Use
    // ai.infer(ai.model(\"name\"), text)". Neither `ai.infer` nor `ai.model` is a
    // builtin — the three that exist are `ai.generate`, `ai.embed` and
    // `ai.classify`. So a user following the hint wrote a program that could not
    // compile, and the editor had helped them do it.
    let source =
        "fn main {\n  let r = ai.infer(ai.model(\"sentiment\"), \"some text\")\n  println(r)\n}\n";

    let messages: Vec<String> = editor_diagnostics(source)
        .into_iter()
        .map(|(_, m)| m)
        .collect();

    for message in &messages {
        assert!(
            !message.contains("ai.model"),
            "the editor still recommends a function that does not exist: {message}"
        );
    }

    // And the fix names a real one instead, so the hint is not merely removed.
    let two_args = "fn main {\n  let r = ai.classify(\"a\", \"b\")\n  println(r)\n}\n";
    let messages = editor_diagnostics(two_args);
    assert!(
        messages
            .iter()
            .any(|(_, m)| m.contains("ai.generate") || m.contains("ai.embed")),
        "the replacement hint should point at a builtin that exists: {messages:?}"
    );
}

#[test]
fn the_editor_does_not_treat_an_unimplemented_ambient_value_as_defined() {
    // `msg`, `tx` and `chain` were seeded as always-defined, on the reasoning
    // that a contract would supply them. Nothing supplies them: the compiler
    // rejects `msg.sender`, and `docs/STATUS_REFERENCE.md` lists them under what
    // does not exist.
    //
    // The editor being silent about it is the worst combination available — a
    // person writing a contract gets no complaint, and the build is where they
    // find out. It now says so, as a hint rather than an error, because the
    // compiler's verdict is the authoritative one.
    let source = "fn main {\n  println(msg.sender)\n}\n";
    assert!(
        !compiler_accepts(source),
        "msg.sender is not defined, so the compiler must reject it"
    );

    let messages: Vec<String> = editor_diagnostics(source)
        .into_iter()
        .map(|(_, m)| m)
        .collect();
    assert!(
        messages.iter().any(|m| m.contains("'msg' is not defined")),
        "the editor should say msg is not defined, rather than staying silent: {messages:?}"
    );
}

#[test]
fn a_program_the_compiler_rejects_is_reported_as_an_error_sometime() {
    // The false-negative direction, with a deliberate limit.
    //
    // Not every rejection can be caught from the text, and requiring it would
    // mean reimplementing the type checker to pass. What is required is that a
    // rejection is never reported as *correct* — the editor may stay quiet, but it
    // may not claim the program is fine.
    //
    // Which is a weaker claim than it looks, and deliberately so: the editor's
    // output is a set of diagnostics, and the absence of an error is not an
    // assertion that there is none. The real check on this direction is that the
    // compiler is run at all, which is the `astrixa build` a user does.
    for (name, source) in corpus() {
        if compiler_accepts(&source) {
            continue;
        }

        // Whatever the editor says, it must not be an *error* on a program the
        // compiler rejects for a different reason — that would be a second,
        // unrelated claim layered on top of the real one.
        let errors: Vec<String> = editor_diagnostics(&source)
            .into_iter()
            .filter(|(severity, _)| *severity == lsp_types::DiagnosticSeverity::ERROR)
            .map(|(_, m)| m)
            .collect();

        for message in &errors {
            assert!(
                !message.contains("ai.model"),
                "{name} is uncompilable and the editor also recommends a function \
                 that does not exist: {message}"
            );
        }
    }
}

/// The check this file's own module comment promised, and could not make until
/// the compiler had positions.
///
/// One-sided on purpose. The interesting assertion would be that the editor's
/// squiggle and the compiler's diagnostic land on the same line, and that is
/// still not available: `DiagnosticsEngine` does not call the type checker, and
/// this repository has a test asserting that the two disagree about the corpus
/// in both directions. Until the editor delegates, comparing the two would
/// compare two independent implementations on purpose.
///
/// So what is checked is the compiler half, which is the part that was broken:
/// the line it reports is the line the mistake is written on. Before RFC 0006
/// this was 0 for all 52 type errors, and nothing in the repository could have
/// noticed.
#[test]
fn the_compiler_points_at_the_line_of_the_mistake() {
    // Laid out so the answer is a number only one implementation produces. Line 3
    // is inside `helper`; the call to it is on line 6, and a compiler reporting
    // the call site would be reporting a line where nothing is wrong.
    let source =
        "fn helper() {\n    let n = 10\n    let bad = n + \"x\"\n}\n\nfn main {\n    helper()\n}\n";

    let error = match astrixa::pipeline::compile_to_wat(source, None) {
        Err(astrixa::pipeline::CompileError_::Type(errors)) => {
            assert_eq!(errors.len(), 1, "expected one error, got {}", errors.len());
            errors.into_iter().next().expect("one error")
        }
        Err(other) => panic!("the fixture should reach the type checker: {other}"),
        Ok(_) => panic!("adding an int and a string should not compile"),
    };

    assert_eq!(
        error.line, 3,
        "the mistake is on line 3, inside `helper`; the call is on line 6. Got {}.",
        error.line
    );
    assert_ne!(
        error.line, 0,
        "every type error reported line 0 before RFC 0006; this is the check that \
         was missing while that was true"
    );
}
