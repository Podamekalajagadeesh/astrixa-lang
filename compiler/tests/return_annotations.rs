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
                | StmtKind::ForScope { body, .. }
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

    // 25, not the 270 the RFC's table suggests. The difference is the point and is
    // why the count is done by parsing: 245 of the 270 are in files that do not
    // parse for other reasons, so the parser never reaches their annotations. A
    // grep counts all 270 and this test would be asserting a number the language
    // cannot see.
    assert_eq!(
        total, 25,
        "25 return annotations are in files the parser accepts. If this changed, RFC \
         0008's figures changed with it. The repository has 270 in total; see the RFC for \
         why the difference is 245 and not 0."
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
            Err(CompileError_::Lowering(error)) => {
                panic!("expected parse error, got lowering: {error}")
            }
            Err(CompileError_::Codegen(error)) => {
                panic!("expected parse error, got codegen: {error}")
            }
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

/// Compile `source` and return one string per type error: `line:column: message`.
///
/// Position is asserted alongside content because the "not every path returns"
/// diagnostic's whole job is to point at the construct that misses the return —
/// a message with the right words on the wrong line is a message about a
/// different function.
fn type_errors(source: &str) -> Vec<String> {
    match compile_to_wat(source, None) {
        Err(CompileError_::Type(errors)) => errors
            .into_iter()
            .map(|e| format!("{}:{}: {}", e.line, e.column, e.message))
            .collect(),
        Ok(_) => Vec::new(),
        Err(CompileError_::Parse(error)) => {
            panic!(
                "expected a type error, got a parse error: {}",
                error.message
            )
        }
        Err(CompileError_::Lowering(error)) => panic!("unexpected lowering error: {error}"),
        Err(CompileError_::Codegen(error)) => panic!("unexpected codegen error: {error}"),
    }
}

#[test]
fn a_declared_return_type_that_is_missing_on_one_if_branch_is_rejected() {
    // The case RFC 0008 left open, and the reason the annotation could be
    // advisory: a body that returns from the `then` arm and from nowhere else
    // satisfies every check that looks at the *set* of return types — there is
    // one, and it is `Int` — and then compiles to a function that hands its
    // caller a fabricated `0` on the path that missed the return, because
    // lowering appends `i32.const 0; return` to any function whose last
    // instruction is not a return.
    let source = "fn pick(c: int) -> int {\n  if c {\n    return 1\n  }\n}\n";
    let errors = type_errors(source);
    assert_eq!(errors.len(), 1, "one missing path, one error: {errors:?}");
    assert!(
        errors[0].contains("not every path"),
        "the error should say not every path returns: {}",
        errors[0]
    );
    assert!(
        errors[0].contains("'pick'") && errors[0].contains("Int"),
        "the error should name the function and the declared type: {}",
        errors[0]
    );
    assert_eq!(
        errors[0].split(':').next(),
        Some("2"),
        "reported at the `if` that misses the `else`, not at the declaration: {}",
        errors[0]
    );
}

#[test]
fn a_declared_return_type_is_satisfied_when_both_if_branches_return() {
    // The other half, as a control: both arms return, so no path reaches the
    // end, and a check that rejected *any* `if` inside an annotated function
    // would be a check that rejects correct programs.
    assert!(
        compile_to_wat(
            "fn pick(c: int) -> int {\n  if c {\n    return 1\n  } else {\n    return 2\n  }\n}\n",
            None
        )
        .is_ok(),
        "a function whose if/else arms both return must compile"
    );

    // And the same guarantee written as a return *after* the `if` rather than
    // in an `else`. The path that misses the then-arm reaches the second
    // return, so this is exhaustive too — which is what separates the rule
    // from "an `if` in an annotated function is an error".
    assert!(
        compile_to_wat(
            "fn pick(c: int) -> int {\n  if c {\n    return 1\n  }\n  return 2\n}\n",
            None
        )
        .is_ok(),
        "a return after an if covers the path that misses the if"
    );
}

#[test]
fn a_return_from_inside_a_loop_is_not_a_return_on_every_path() {
    // A loop may run zero times, so a `return` in its body returns only on the
    // paths that enter the body. Crediting it would mean every
    // `while ... { return x }` compiled to a function that returns `0` when the
    // condition was false on the first test — the same fabricated value, one
    // loop further from the annotation.
    let source = "fn first(n: int) -> int {\n  let i = 0\n  while i < n {\n    return i\n  }\n}\n";
    let errors = type_errors(source);
    assert_eq!(errors.len(), 1, "one missing path, one error: {errors:?}");
    assert!(
        errors[0].contains("not every path"),
        "the error should say not every path returns: {}",
        errors[0]
    );
    // At the `let`, the first statement that does not return and is not
    // followed by one: the loop is the construct without the guarantee, and
    // the walk prefers a branching statement over a plain one, so this is the
    // `while` rather than the binding above it.
    assert_eq!(
        errors[0].split(':').next(),
        Some("3"),
        "reported inside the body, at the loop that cannot guarantee a return: {}",
        errors[0]
    );

    // A `for` loop is the same question with the same answer. The parser
    // desugars it into a binding, a `while true` and a `break`, wrapped in a
    // `Block`, so the body arrives as a nested sequence and the loop inside it
    // still answers "may run zero times".
    //
    // This used to report the older "never returns a value" wording, because
    // return collection walked a second, narrower copy of the body that did
    // not descend into the desugaring's `Block`. The walk-time collection in
    // the checker sees the `return i` inside the loop, so the body is known to
    // *have* a return — it just cannot guarantee reaching it on every path,
    // which is the same answer the `while` above gets, with the same wording.
    let source = "fn first(n: int) -> int {\n  for i in 0..n {\n    return i\n  }\n}\n";
    let errors = type_errors(source);
    assert_eq!(errors.len(), 1, "one missing path, one error: {errors:?}");
    assert!(
        errors[0].contains("not every path"),
        "a for loop does not turn the body into a returning one: {}",
        errors[0]
    );

    // A loop is not a return even when its body is guaranteed to be entered
    // once by every caller — the guarantee has to come from the code, not from
    // what the author expects the arguments to be.
    assert!(
        compile_to_wat(
            "fn f(n: int) -> int {\n  while n > 0 {\n    return 1\n  }\n  return 0\n}\n",
            None
        )
        .is_ok(),
        "the loop still does not guarantee a return, but the statement after it does"
    );
}

#[test]
fn a_return_inside_a_for_loop_is_collected_for_the_declared_check() {
    // Return collection used to walk a second, narrower copy of the body
    // that did not descend into the `Block` the `for` desugaring wraps
    // itself in, so a `return` inside a `for` was invisible to the declared
    // return check. `-> int { for … { return "a" } return 5 }` type-checked
    // — the only return the checker saw was the `5` — and the caller of a
    // function that promised an Int received a string pointer.
    //
    // The walk-time collection sees every return exactly once, wherever the
    // desugaring nests it, so the string is the offending one and is named
    // as such.
    let source = "fn f() -> int {\n  for i in 0..3 {\n    return \"a\"\n  }\n  return 5\n}\n";
    let errors = type_errors(source);
    assert_eq!(
        errors.len(),
        1,
        "one string where an Int was promised, one error: {errors:?}"
    );
    assert!(
        errors[0].contains("'f' is declared to return Int but returns String"),
        "the declaration should name the type that was actually returned: {}",
        errors[0]
    );
    assert_eq!(
        errors[0].split(':').next(),
        Some("3"),
        "reported at the offending return inside the loop: {}",
        errors[0]
    );
}

#[test]
fn a_function_whose_only_return_sits_in_a_for_loop_is_inferred_from_it() {
    // The other half of the same collection gap, from the caller's side. A
    // function whose every `return` sat inside a `for` collected nothing,
    // was inferred void, and its callers were then rejected for using a
    // value the function plainly produces: `println(f())` reported
    // "'println' expects a string or int argument, got Void".
    assert!(
        compile_to_wat(
            "fn f() {\n  for i in 0..3 {\n    return 7\n  }\n}\nfn main {\n  println(f())\n}\n",
            None
        )
        .is_ok(),
        "a for-loop return is a return, and inference must count it"
    );

    // The `while` spelling of the same program collected correctly even
    // before the fix, so this control must keep compiling: the question is
    // the desugaring's `Block`, not loops in general.
    assert!(
        compile_to_wat(
            "fn f() {\n  while true {\n    return 7\n  }\n}\nfn main {\n  println(f())\n}\n",
            None
        )
        .is_ok(),
        "the while spelling was never the broken one"
    );
}

#[test]
fn unreachable_code_after_an_unconditional_return_is_not_a_fall_through() {
    // A `return` ends its path, so whatever is written after it is not a path
    // to the end of the body. A check that kept walking would treat the
    // statements after the return as reachable and reject functions that are
    // correct — and, worse, would be a check whose answer depended on how
    // much dead code a reader happened to leave in.
    assert!(
        compile_to_wat("fn f() -> int {\n  return 1\n  println(99)\n}\n", None).is_ok(),
        "code after an unconditional return is unreachable, not a fall-through"
    );
    assert!(
        compile_to_wat(
            "fn f(c: int) -> int {\n  if c {\n    return 1\n  } else {\n    return 2\n  }\n  return 3\n}\n",
            None
        )
        .is_ok(),
        "a return after a fully-returning if/else is unreachable too"
    );
}

#[test]
fn a_try_catch_is_rejected_whatever_its_bodies_would_have_credited() {
    // Was `a_try_catch_credits_only_what_its_try_body_guarantees`. Both halves
    // it pinned are subsumed by RFC 0011 §4.3: the try body's guarantee was
    // counted (a `fn f(n: int) -> int` whose try body returned was accepted),
    // and the catch body's return was not (one missing path, one error). The
    // construct is now refused before either question can arise, so the three
    // shapes this test asked about each assert the refusal instead — the same
    // three programs, none of which can now be accepted or measured.
    let rejection = "try/catch cannot be used: control transfer into `catch` is unimplemented";

    // A try body that returns on every path: accepted before, refused now.
    let source =
        "fn f(n: int) -> int {\n  try {\n    return n\n  } catch (e) {\n    println(e)\n  }\n}\n";
    let errors = type_errors(source);
    assert!(
        errors.iter().any(|e| e.contains(rejection)),
        "the annotation no longer negotiates with a construct that cannot run: {errors:?}"
    );

    // A return only in the catch body: one missing-path error before, refused
    // now — the refusal arriving alongside whatever the all-path rule still
    // says about the bodies, because both remain true of this program.
    let source =
        "fn f(n: int) -> int {\n  try {\n    println(n)\n  } catch (e) {\n    return 0\n  }\n}\n";
    let errors = type_errors(source);
    assert!(
        errors.iter().any(|e| e.contains(rejection)),
        "the catch body's return counts for nothing because the construct is refused: {errors:?}"
    );

    // A return after the whole construct: accepted before, refused now.
    let source =
        "fn f(n: int) -> int {\n  try {\n    return n\n  } catch (e) {\n    let x = 1\n  }\n  return 9\n}\n";
    let errors = type_errors(source);
    assert!(
        errors.iter().any(|e| e.contains(rejection)),
        "the fallback return after the construct cannot cover it either: {errors:?}"
    );
}

#[test]
fn the_all_paths_check_leaves_every_unannotated_function_alone() {
    // The compatibility line, and the one that keeps this from breaking every
    // procedure in the corpus. An unannotated function is a procedure: its
    // return type is inferred from the `return` statements it has, and a body
    // that returns from one branch and from nowhere else is a body whose
    // inferred type is whatever that one return was. Making that an error is a
    // separate decision, and one the annotation already makes for you.
    assert!(
        compile_to_wat(
            "fn f(c: int) {\n  if c {\n    return 1\n  }\n}\nfn main {\n  f(1)\n}\n",
            None
        )
        .is_ok(),
        "an unannotated function must not be held to the all-paths rule"
    );
    // A `return` inside a loop in an unannotated function is exempt too. The
    // `return` takes an expression — the grammar has no bare `return` — so the
    // body returns a value on the path that enters the loop, and the inferred
    // type is that value's. Nothing here is a promise about every path.
    assert!(
        compile_to_wat(
            "fn f(n: int) {\n  while n > 0 {\n    return 1\n  }\n}\nfn main {\n  f(1)\n}\n",
            None
        )
        .is_ok(),
        "including when the only return is inside a loop"
    );
    // A declared `-> void` is exempt by the same reasoning — it promises
    // nothing — but `void` is not a name the type parser recognises: it becomes
    // a record annotation, and a record-returning function is held to the rule
    // like any other declared type, which is what the case below asserts. The
    // `Type::Void` carve-out in the checker is therefore unreachable from
    // source today, and is there so the day `void` is a real annotation the
    // exemption is already written rather than added by removing a check.
    let source = "struct Point {\n  x: int\n}\nfn f(c: int) -> Point {\n  if c {\n    let p = Point { x: 1 }\n    return p\n  }\n}\n";
    let errors = type_errors(source);
    assert_eq!(errors.len(), 1, "one missing path, one error: {errors:?}");
    assert!(
        errors[0].contains("not every path"),
        "a record-returning function is held to the rule like any other declared type: {}",
        errors[0]
    );
    assert!(
        compile_to_wat(
            "struct Point {\n  x: int\n}\nfn f(c: int) -> Point {\n  if c {\n    let p = Point { x: 1 }\n    return p\n  }\n  let q = Point { x: 2 }\n  return q\n}\n",
            None
        )
        .is_ok(),
        "and both paths returning satisfies it"
    );
}

#[test]
fn a_returning_function_inside_a_body_does_not_return_for_the_outer_one() {
    // The nested function's body does not run when the outer function is
    // called, so its `return` cannot return for the outer function. Crediting
    // it would make every outer body whose inner function returns look
    // exhaustive. The language has no nested `fn` statement, so this is
    // stated as the same rule against the nearest thing it can reach: an inner
    // function's return type is its own, and the outer body's paths are its
    // own.
    let source = "fn outer(c: int) -> int {\n  if c {\n    return 5\n  }\n}\n";
    let errors = type_errors(source);
    assert_eq!(errors.len(), 1, "one missing path, one error: {errors:?}");
    assert!(
        errors[0].contains("not every path"),
        "the outer body is judged on the outer body: {}",
        errors[0]
    );
}

#[test]
fn unannotated_returns_are_inferred_in_source_order() {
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
    assert!(
        compile_to_wat(
            "struct Point { value: int }\nfn make_point() { return Point { value: 9 } }\nfn middle() { return make_point() }\nfn outer() { return middle() }\nfn main { println(outer().value) }\n",
            None
        )
        .is_ok(),
        "aggregate return types must propagate through a callee-first unannotated chain"
    );
    assert!(
        compile_to_wat(
            "struct Point { value: int }\nfn outer() { return middle() }\nfn middle() { return make_point() }\nfn make_point() -> Point { return Point { value: 9 } }\nfn main { println(outer().value) }\n",
            None
        )
        .is_err(),
        "a forward call to an unannotated function must not acquire an order-dependent signature"
    );
    assert!(
        compile_to_wat(
            "struct Point { value: int }\nfn recursive(n: int) { if n == 0 { return Point { value: 1 } } return recursive(n - 1) }\nfn main { println(recursive(0).value) }\n",
            None
        )
        .is_err(),
        "an unannotated recursive aggregate return requires an explicit annotation"
    );
    assert!(
        compile_to_wat(
            "struct Point { value: int }\nfn first(n: int) { if n == 0 { return Point { value: 1 } } return second(n - 1) }\nfn second(n: int) { if n == 0 { return Point { value: 2 } } return first(n - 1) }\nfn main { println(first(0).value) }\n",
            None
        )
        .is_err(),
        "mutually recursive unannotated aggregate returns require explicit annotations"
    );
    assert!(
        compile_to_wat(
            "struct Point { value: int }\nfn first(n: int) -> Point { if n == 0 { return Point { value: 1 } } return second(n - 1) }\nfn second(n: int) -> Point { if n == 0 { return Point { value: 2 } } return first(n - 1) }\nfn main { println(first(0).value) }\n",
            None
        )
        .is_ok(),
        "explicit annotations provide stable signatures for mutual recursion"
    );
}
