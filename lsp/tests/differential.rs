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

    // Narrowed once already and now generalised. The original forbade the *name*
    // `ai.model` appearing anywhere, which stopped being right the moment the
    // editor started reporting what the compiler says: `ai_test.ax` really does
    // call `ai.model`, and "no function named 'ai.model'" is the correct thing to
    // say about it. Naming the function again would keep a test that passes by
    // accident the next time the editor invents a *different* one.
    assert_recommends_only_real_functions(&messages, "the editor");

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

        // Generalised for the same reason: a message may *name* a missing
        // function — that is the compiler doing its job — but must never tell the
        // user to call one.
        assert_recommends_only_real_functions(&errors, &name);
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

/// Every function name a message tells the reader to call.
///
/// A recommendation, not a mention. "no function named 'ai.model'" names a
/// function that is missing and is the compiler doing its job; "Use
/// ai.infer(ai.model(\"name\"), text)" tells a reader to call one that does not
/// exist and is the editor inventing an API. The imperative is the whole
/// difference, so it is what this looks for.
///
/// The original version of this check named `ai.model` explicitly, because that
/// was the one bug found. Naming it again would keep a test that passes by
/// accident the next time the editor invents a different function.
fn recommended_functions(message: &str) -> Vec<String> {
    let mut out = Vec::new();
    for lead in ["Use ", "use ", "Try ", "try ", "instead use ", "or use "] {
        let mut rest = message;
        while let Some(at) = rest.find(lead) {
            rest = &rest[at + lead.len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
                .collect();
            if name.contains('.') && !name.ends_with('.') {
                out.push(name);
            }
        }
    }
    out
}

/// Assert that nothing in these messages tells the reader to call a function that
/// is not a builtin.
///
/// `astrixa::stdlib::is_stdlib` is reachable here because RFC 0007 made the
/// compiler a run-time dependency, so this can ask the language rather than keep
/// its own list of what exists — which is the mistake the original check made, and
/// the reason the grammar test in the compiler exists at all.
fn assert_recommends_only_real_functions(messages: &[String], context: &str) {
    for message in messages {
        for name in recommended_functions(message) {
            assert!(
                astrixa::stdlib::is_stdlib(&name),
                "{context}: a message recommends calling '{name}', which is not a builtin.\n\
                 The three that exist under `ai` are generate, embed and classify.\n  \
                 message: {message}"
            );
        }
    }
}

/// The check this file's module comment used to say it could not make, now that
/// the compiler has positions.
///
/// Both directions over the whole corpus, which is the only way to say "the editor
/// and the compiler agree" without it meaning "they agree on the three programs
/// whose type errors happen to be about `+`":
///
/// - the editor reports no ERROR on a program the compiler accepts
/// - the editor reports an ERROR on a line the compiler also reported, for every
///   program the compiler rejects
///
/// The second is the one that could not be written before RFC 0006, and it is the
/// one that finds things: writing it found three error sites in the module loader
/// that still reported line 0, on a program the editor placed at line 1 and the
/// compiler at line 0. An import that cannot be resolved is the most common first
/// error a person meets when writing an import, and the message does not say which
/// import failed.
#[test]
fn the_editor_and_the_compiler_agree_on_which_line() {
    let mut checked = 0;
    let mut agreed = 0;

    for (name, source) in corpus() {
        let compiler_lines: Vec<usize> = match astrixa::pipeline::compile_to_wat(&source, None) {
            Ok(_) => Vec::new(),
            Err(astrixa::pipeline::CompileError_::Type(errors)) => {
                errors.iter().map(|e| e.line).collect()
            }
            Err(astrixa::pipeline::CompileError_::Parse(error)) => vec![error.line],
            Err(astrixa::pipeline::CompileError_::Lowering(error))
            | Err(astrixa::pipeline::CompileError_::Codegen(error)) => vec![error.line],
        };

        // The editor's 0-based LSP line, back to the compiler's 1-based source
        // line, so the two are comparable. Getting this conversion wrong would
        // make every assertion here pass by accident on a one-line program, which
        // is why the offsets are explicit rather than compared as they arrive.
        let editor_lines: Vec<usize> = DiagnosticsEngine::new()
            .analyse(&source)
            .into_iter()
            .filter(|d| d.severity == Some(lsp_types::DiagnosticSeverity::ERROR))
            .map(|d| d.range.start.line as usize + 1)
            .collect();

        checked += 1;

        if compiler_lines.is_empty() {
            assert!(
                editor_lines.is_empty(),
                "{name} compiles, so the editor has nothing to object to, but it reported \\
                 errors on lines {editor_lines:?}. A false positive is the direction a \\
                 user pays for most: it teaches them to ignore squiggles."
            );
            agreed += 1;
            continue;
        }

        assert!(
            !editor_lines.is_empty(),
            "{name} does not compile — the compiler reported line(s) {compiler_lines:?} — \\
             and the editor reported nothing at all. This is the gap RFC 0007 exists \\
             to close: a type error the editor's text rules do not recognise was \\
             invisible until the build."
        );

        for line in &editor_lines {
            assert!(
                compiler_lines.contains(line),
                "{name}: the editor reported an error on line {line} and the compiler \\
                 reported {compiler_lines:?}. Either one is misplaced."
            );
        }
        agreed += 1;
    }

    assert!(
        checked >= 20 && agreed == checked,
        "expected at least 20 corpus programs and full agreement, checked {checked}, \\
         agreed {agreed}"
    );
}

/// The compiler never reports line 0 for a program it managed to parse.
///
/// A direct statement of the invariant RFC 0006 restored and the loader work
/// finished. Kept as its own test because it is the one property that is true of
/// *every* diagnostic rather than of a sample, and because it can be violated by
/// a new error site that the corpus does not happen to reach.
#[test]
fn no_diagnostic_is_placed_at_line_zero() {
    for (name, source) in corpus() {
        let errors = match astrixa::pipeline::compile_to_wat(&source, None) {
            Ok(_) => continue,
            Err(astrixa::pipeline::CompileError_::Type(errors)) => errors,
            Err(astrixa::pipeline::CompileError_::Parse(error)) => vec![error],
            Err(astrixa::pipeline::CompileError_::Lowering(error))
            | Err(astrixa::pipeline::CompileError_::Codegen(error)) => vec![error],
        };
        for error in &errors {
            assert_ne!(
                error.line, 0,
                "{name} produced a diagnostic on line 0: {error}\\n\\
                 Every one of the 52 type-error sites and the 4 in the module loader \\
                 was converted from a literal 0 to a span. A new site has not been."
            );
        }
    }
}

/// Delegation is a floor, not a replacement: the editor's better wording survives.
///
/// A test that only counted diagnostics would not notice losing this, and losing
/// it would be a silent regression in the thing RFC 0007 was for. The compiler's
/// message here is `var` is not declared — true, and no help at all to someone
/// who has written JavaScript their whole life.
#[test]
fn the_editor_explains_what_the_compiler_only_states() {
    let source = "fn main {\n    var count = 42\n    println(count)\n}\n";
    let messages: Vec<String> = DiagnosticsEngine::new()
        .analyse(source)
        .into_iter()
        .map(|d| d.message)
        .collect();

    assert!(
        messages
            .iter()
            .any(|m| m.contains("Use 'let' instead of 'var'")),
        "the editor's explanation of `var` should survive delegation. Got: {messages:?}"
    );
}

/// And the check it replaced was removed, so the two are not both reporting.
///
/// The editor used to count commas in `ai.classify(...)` to get an arity, and the
/// compiler has builtin arity checking. Two sources for one fact is how the
/// `fn main {` false positive happened.
#[test]
fn the_arity_is_reported_once_by_the_compiler() {
    let source = "fn main {\n    let c = ai.classify(\"a\", \"b\")\n    println(c)\n}\n";
    let arity_messages: Vec<String> = DiagnosticsEngine::new()
        .analyse(source)
        .into_iter()
        .map(|d| d.message)
        .filter(|m| m.contains("expects 1 argument"))
        .collect();

    assert_eq!(
        arity_messages.len(),
        1,
        "the arity should be reported by the compiler alone. Got: {arity_messages:?}"
    );
}
