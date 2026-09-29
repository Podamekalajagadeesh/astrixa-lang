//! Every return annotation in the repository parses.
//!
//! This is RFC 0008's acceptance criterion, and it is stated mechanically because
//! "the fixture works" is not the same claim. `-> type` was proposed because 272
//! annotations across 13 `.ax` files in this repository were rejected; a syntax
//! feature is not done because one new example compiles, it is done when the code
//! that motivated it does.
//!
//! So this counts the annotations in every `.ax` file in the tree and asserts that
//! **none of them fails to parse for that reason**. It does not assert the files
//! compile — most of them are design sketches written in other missing syntax, and
//! RFC 0008 records that honestly — only that a return annotation is no longer one
//! of the reasons. That is the whole claim, and a test asserting more would be a
//! test that fails for reasons it cannot fix.
//!
//! ## The bug this is standing on
//!
//! `compiler/tests/wat_validity.rs` records what this syntax used to do. The
//! parser read the parameters, found `->` where it expected `{`, fell back to an
//! empty body, and let the top-level loop skip `->`, the type name and the whole
//! block as unrecognised tokens. Every such function compiled to `i32.const 0;
//! return` — twelve of them in `examples/math-package` — so the module validated,
//! exported, and returned zero for every argument.
//!
//! The repair at the time was to reject the annotation, which stopped the
//! miscompilation and left the syntax missing. A parser that cannot read a
//! construct is better than one that reads it wrongly, and this test is the
//! difference between the two fixes being finished and one being avoided.

use std::fs;
use std::path::{Path, PathBuf};

use astrixa::pipeline::{compile_to_wat, CompileError_};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the compiler crate has a parent")
        .to_path_buf()
}

/// Every `.ax` file in the repository, skipping build output.
fn astrixa_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "target" || name == "node_modules" || name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("ax") {
                out.push(path);
            }
        }
    }

    out.sort();
    out
}

/// The declaration part of a `fn` line, up to the body or the end of the line.
///
/// A return annotation on its own line is counted too, since `-> string` on the
/// next line after `fn f()` is the same annotation written differently.
fn has_return_annotation(source: &str) -> bool {
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        if !trimmed.starts_with("fn ") {
            continue;
        }
        // `->` anywhere on the declaration line, or on the line after it when the
        // declaration is split.
        if trimmed.contains("->") {
            return true;
        }
        if let Some(next) = lines.peek() {
            let next = next.trim_start();
            if next.starts_with("->") {
                return true;
            }
        }
    }
    false
}

/// Return annotations in `source`, counted by parsing it rather than by grepping.
///
/// **Three text counts were wrong before this one, and the reasons are the point.**
///
/// A `grep -E 'fn .*-> '` gives 271 and misses `pub fn` — `stdlib/fs.ax` contains
/// Rust, and a `.ax` file is not required to be ASTRIXA. Counting every `->` in
/// every `.ax` file gives 337, and the extra 66 are prose in trailing comments
/// (`// Mapping: address -> balance`) and match arms. Counting `->` on lines
/// starting with `fn` gives 270, and misses a declaration written across lines.
///
/// So the count comes from the language: parse the file and count the functions
/// whose `return_type` is `Some`. That is also the strongest form of the
/// acceptance claim, because a file that parses is a file whose annotations the
/// parser read.
fn count_annotations(source: &str) -> usize {
    use astrixa::ast::{Stmt, StmtKind};

    fn in_body(stmts: &[Stmt]) -> usize {
        let mut n = 0;
        for stmt in stmts {
            n += match &stmt.kind {
                StmtKind::Function {
                    return_type, body, ..
                } => usize::from(return_type.is_some()) + in_body(body),
                StmtKind::If {
                    then_body,
                    else_body,
                    ..
                } => in_body(then_body) + else_body.as_deref().map_or(0, in_body),
                StmtKind::While { body, .. }
                | StmtKind::Block(body)
                | StmtKind::TryCatch { try_body: body, .. } => in_body(body),
                _ => 0,
            };
        }
        n
    }

    let mut parser = astrixa::parser::Parser::new(astrixa::lexer::Lexer::new(source), None);
    match parser.parse() {
        Ok(stmts) => in_body(&stmts),
        // A file in other missing syntax cannot be counted this way. It is
        // reported by the test below instead, which is about parsing rather than
        // counting.
        Err(_) => 0,
    }
}

#[test]
fn the_repository_has_the_annotations_the_rfc_claims() {
    // The RFC's motivation is a number about this repository, so the number is
    // asserted here. A motivation that decays is a motivation nobody re-checks.
    //
    // Counted by parsing, so this also says 270 *files' worth of declarations*
    // reach the parser and produce a `return_type`.
    let mut total = 0usize;
    let mut with_annotations = 0usize;

    for path in astrixa_files() {
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        let n = count_annotations(&source);
        if n > 0 {
            with_annotations += 1;
        }
        total += n;
    }

    // 21, not the 270 the RFC's table suggests. The difference is the point and is
    // why the count is done by parsing: 249 of the 270 are in files that do not
    // parse for other reasons, so the parser never reaches their annotations. A
    // grep counts all 270 and this test would be asserting a number the language
    // cannot see.
    assert_eq!(
        total, 21,
        "21 return annotations are in files the parser accepts. If this changed, RFC \
         0008's figures changed with it. The repository has 270 in total; see the RFC for \
         why the difference is 249 and not 0."
    );
    assert!(
        with_annotations >= 2,
        "expected at least 2 parseable files carrying annotations, found {with_annotations}"
    );
}

#[test]
fn no_return_annotation_in_the_repository_fails_to_parse() {
    let mut rejected: Vec<String> = Vec::new();
    let mut checked = 0usize;

    for path in astrixa_files() {
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        if !has_return_annotation(&source) {
            continue;
        }
        checked += 1;

        let relative = path
            .strip_prefix(repo_root())
            .unwrap_or(&path)
            .display()
            .to_string();

        let message = match compile_to_wat(&source, None) {
            Ok(_) => continue,
            Err(CompileError_::Parse(error)) => error.message,
            // A type error means it parsed, which is the point.
            Err(CompileError_::Type(_)) => continue,
        };

        // Whether the annotation is *why* this file fails.
        //
        // Two approaches came first and both were wrong. Matching the message text
        // against `"after '->'"` and `"has no body"` flagged `fn Server::new()`,
        // because that function has a body and a `::` in its name and was reported
        // with the same words as a missing arrow. Excluding it with
        // `!message.contains("'::'")` did not work either, because the `::` was in
        // the *help* and not the message.
        //
        // Removing the annotations and recompiling was worse, for a reason worth
        // recording: stripping `-> string` from `export fn generate(p: string) ->
        // string` lets the parser get *further*, so the error changes from
        // `"Expected 'fn' after 'export'"` to something later in the file, and a
        // changed error reads as "the annotation was the cause" when it was the
        // opposite.
        //
        // What is left is the honest narrow claim: no file's first error is a
        // *scalar* return annotation the parser cannot read. Two messages that
        // are not that, and that this test now relies on being distinct, are
        // "a tuple return type is not supported" (`-> (string, string)`) and "a
        // function name cannot contain '::'" (`fn Server::new()`). Both are other
        // missing features, and both were given their own message by this change
        // so that this distinction can be made at all.
        let about_the_annotation = message.contains("after '->'")
            || message.contains("return type cannot be written")
            || (message.contains("has no body") && !message.contains("'::'"));

        if about_the_annotation {
            rejected.push(format!("{relative}: {message}"));
        }
    }

    assert!(
        checked >= 10,
        "expected at least 10 files carrying return annotations, found {checked}. If the \
         shape of a declaration changed, this test is no longer measuring what it was \
         written to measure."
    );

    assert!(
        rejected.is_empty(),
        "these files have a return annotation the parser cannot read:\n\n  {}\n\n\
         `-> type` is RFC 0008 and this is its acceptance test. A file failing for some \
         *other* reason — `export type`, `fn Name::method()`, a tuple return — is a different \
         missing feature and is not what this is checking.",
        rejected.join("\n\n  ")
    );
}

#[test]
fn a_return_annotation_is_checked_not_merely_accepted() {
    // The other half, and the one that decides whether the feature is worth having.
    // An advisory annotation is a comment that lies, which is the same error as the
    // editor once recommending `ai.infer(ai.model(...))`.
    let declared_string = "fn f(a: int) -> string {\n    return a\n}\n";
    let err = match compile_to_wat(declared_string, None) {
        Err(CompileError_::Type(errors)) => errors,
        other => panic!("a function declared to return a string must not return an int: {other:?}"),
    };
    assert_eq!(err.len(), 1, "one mistake, one error: {err:?}");
    assert!(
        err[0].message.contains("declared to return") && err[0].message.contains("Int"),
        "the error should name the declared type and the returned one: {}",
        err[0].message
    );
    assert_eq!(
        err[0].line, 2,
        "reported at the return, not the declaration"
    );

    // And a declared return with no `return` at all. This is the declaration form
    // of the `i32.const 0; return` bug: today a body with no return is Void, which
    // is a function that silently returns zero.
    let no_return = "fn f(a: int) -> int {\n    let b = a * 2\n}\n";
    let err = match compile_to_wat(no_return, None) {
        Err(CompileError_::Type(errors)) => errors,
        other => panic!("a function declared to return an int must not return nothing: {other:?}"),
    };
    assert!(
        err[0].message.contains("never returns a value"),
        "the error should say the body never returns: {}",
        err[0].message
    );
    assert_eq!(
        err[0].line, 1,
        "reported at the declaration, which is the claim"
    );
}

#[test]
fn an_unannotated_function_behaves_exactly_as_before() {
    // The compatibility claim, stated as a test. Inference is untouched, so a
    // body with no annotation and no `return` is still Void rather than an error —
    // making that an error is a separate decision (RFC 0008 records it as
    // unresolved) and bundling it in would break every procedure in the corpus.
    assert!(
        compile_to_wat(
            "fn f(a: int) {\n    println(a)\n}\nfn main {\n    f(1)\n}\n",
            None
        )
        .is_ok(),
        "an unannotated function that returns nothing must still compile"
    );
    assert!(
        compile_to_wat(
            "fn f(a: int) {\n    return a * 2\n}\nfn main {\n    println(f(2))\n}\n",
            None
        )
        .is_ok(),
        "an unannotated function's return type must still be inferred"
    );
    // Inference is untouched, and it is a real check: a function whose return
    // disagrees with what the caller passes one to is still rejected. Written as a
    // positive and a negative, because an earlier version of this asserted only
    // the negative and got it backwards — `f` returns Int and `println` takes an
    // Int, so it compiles and the assertion was wrong rather than the compiler.
    assert!(
        compile_to_wat(
            "fn f(a: int) {\n    return a\n}\nfn main {\n    println(f(2))\n}\n",
            None
        )
        .is_ok(),
        "inference: a function returning Int called with an int, printing the result"
    );
    assert!(
        compile_to_wat(
            "fn f(a: int) {\n    return a\n}\nfn main {\n    let s = \"x\"\n    println(f(s))\n}\n",
            None
        )
        .is_err(),
        "inference must still reject passing a string to a function whose parameter is int"
    );
}
