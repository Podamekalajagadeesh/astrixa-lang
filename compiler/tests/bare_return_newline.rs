//! RFC 0011 §1.2 — the line after a `return`.
//!
//! `return` takes a value only when both halves of §1.2's rule hold: the value's
//! first token begins on the same line as the `return`, *and* that token can
//! begin an expression. Rule 2 is the predicate `starts_expression` has always
//! been; rule 1 is new and can only ever *remove* a parse, so nothing here can
//! accept a program the old parser refused.
//!
//! Two ways to assert the boundary, because the rule is a parse-time decision
//! and its consequence is a runtime one. `return_shapes` reads the AST — a
//! `StmtKind::Return` carrying `None` is a bare return, `Some(_)` a valued one —
//! so every row of §1.2's boundary table is checked where the decision is made,
//! including the rows whose programs are rejected (the checker's Void answer is
//! the observable trace of a parse that came out bare). The behavioural claim
//! that started the finding — the statement after a bare `return` does not run —
//! is asserted by actually running the module.
//!
//! The five shapes §1.2 lists as required regressions are all here; the two it
//! says are already pinned (`return 42`, `return` then `let`) are re-asserted at
//! the parse level so the list reads complete in one file, with the runtime half
//! of the `let` shape left where it lives in `bare_return.rs`.

use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

struct HostState {
    output: String,
}

fn decode_c_string(caller: &Caller<'_, HostState>, ptr: i32) -> String {
    let memory = match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };
    let bytes = memory.data(caller);
    let start = ptr as usize;
    let mut end = start;
    while end < bytes.len() && bytes[end] != 0 {
        end += 1;
    }
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

struct RunOutcome {
    output: String,
    trap: Option<String>,
}

/// Compile `source`, validate the module, run it in `wasmi`, call `main`.
///
/// Validation is included for the same reason `bare_return.rs` includes it: the
/// operand-stack check that every generated `(result i32)` function owes the
/// validator is what a `return` with nothing to return would fail.
fn run(source: &str) -> Result<RunOutcome, String> {
    let wat = astrixa::pipeline::compile_to_wat(source, Some("bare_return_newline.ax"))
        .map_err(|e| format!("REJECTED: {}", e.to_string().replace('\n', " | ")))?;
    let wasm = wat::parse_str(&wat).expect("the generated WAT should encode");
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .unwrap_or_else(|e| panic!("generated module is invalid: {e}\n--- wat ---\n{wat}"));

    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should instantiate");

    let mut store = Store::new(
        &engine,
        HostState {
            output: String::new(),
        },
    );
    let mut linker = Linker::new(&engine);

    linker
        .func_wrap(
            "env",
            "println_int",
            |mut caller: Caller<'_, HostState>, n: i32| {
                caller.data_mut().output.push_str(&n.to_string());
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_int should register");
    linker
        .func_wrap(
            "env",
            "print_int",
            |mut caller: Caller<'_, HostState>, n: i32| {
                caller.data_mut().output.push_str(&n.to_string());
            },
        )
        .expect("print_int should register");
    linker
        .func_wrap(
            "env",
            "println_text",
            |mut caller: Caller<'_, HostState>, ptr: i32| {
                let text = decode_c_string(&caller, ptr);
                caller.data_mut().output.push_str(&text);
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_text should register");
    linker
        .func_wrap(
            "env",
            "print_text",
            |mut caller: Caller<'_, HostState>, ptr: i32| {
                let text = decode_c_string(&caller, ptr);
                caller.data_mut().output.push_str(&text);
            },
        )
        .expect("print_text should register");
    linker
        .func_wrap("env", "panic", |_ptr: i32| {})
        .expect("panic should register");

    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate against print/panic");

    let call = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("module should export main")
        .call(&mut store, ());
    Ok(RunOutcome {
        output: store.data().output.clone(),
        trap: call.err().map(|e| e.to_string()),
    })
}

/// The output of a run that must complete, asserting it did.
#[track_caller]
fn run_ok(source: &str) -> String {
    let outcome = run(source).unwrap_or_else(|e| panic!("should compile and run: {e}"));
    if let Some(trap) = &outcome.trap {
        panic!(
            "main should run to completion, but trapped: {trap}\n--- output ---\n{}\n--- source ---\n{source}",
            outcome.output
        );
    }
    outcome.output
}

/// The diagnostic a rejected program produces, as one string.
#[track_caller]
fn rejection(source: &str) -> String {
    astrixa::pipeline::compile_to_wat(source, Some("bare_return_newline.ax"))
        .expect_err("this program should be rejected")
        .to_string()
}

/// Whether each `return` in `source` parsed as valued, in source order.
///
/// Returns sit in function, `if`, `while`, block and `try` bodies, so the walk
/// goes wherever a `Stmt` list can hide one.
#[track_caller]
fn return_shapes(source: &str) -> Vec<bool> {
    use astrixa::ast::{Stmt, StmtKind};

    fn walk(stmts: &[Stmt], out: &mut Vec<bool>) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Return(expr) => out.push(expr.is_some()),
                StmtKind::Function { body, .. } => walk(body, out),
                StmtKind::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    walk(then_body, out);
                    if let Some(else_body) = else_body {
                        walk(else_body, out);
                    }
                }
                StmtKind::While { body, .. }
                | StmtKind::Block(body)
                | StmtKind::ForScope { body, .. }
                | StmtKind::TryCatch { try_body: body, .. } => walk(body, out),
                _ => {}
            }
        }
    }

    let mut parser = astrixa::parser::Parser::new(astrixa::lexer::Lexer::new(source), None);
    let stmts = parser
        .parse()
        .unwrap_or_else(|e| panic!("this program should parse: {e}\n--- source ---\n{source}"));
    let mut shapes = Vec::new();
    walk(&stmts, &mut shapes);
    shapes
}

/// The message of a program that does not parse at all.
#[track_caller]
fn parse_error(source: &str) -> String {
    let mut parser = astrixa::parser::Parser::new(astrixa::lexer::Lexer::new(source), None);
    parser
        .parse()
        .expect_err("this program should not parse")
        .to_string()
}

// ------------------------------- the boundary table, row by row

#[test]
fn a_value_on_the_returns_line_is_valued_and_still_prints() {
    // Table row 1 and required regression three: `return 42` on one line is the
    // shape that must be identical before and after rule 1 — it is the reason
    // the rule is written as a conjunction rather than a newline check alone.
    let source = "fn f() -> int {\n  return 42\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(
        return_shapes(source),
        vec![true],
        "the value is on the line"
    );
    assert_eq!(run_ok(source), "42\n");
}

#[test]
fn an_expression_starting_on_the_next_line_makes_the_return_bare() {
    // Table row 2. Before the rule this parsed as `return println(1)` — the
    // statement was swallowed as the value and ran.
    let source = "fn f() {\n  return\n  println(1)\n}\nfn main {\n  f()\n  println(2)\n}\n";
    assert_eq!(
        return_shapes(source),
        vec![false],
        "the expression's first token is on the line after the return"
    );
}

#[test]
fn a_parenthesised_call_on_the_next_line_is_bare_too() {
    // Row 2 with `(` as the head — the shape RFC 0011's `e5` probe ran before
    // the rule, where `return\n(g())` parsed as a valued `return (g())` and the
    // call ran as the value. `(` is not on rule 2's list, so this is the row
    // where rule 1 is the *only* thing that can make the return bare.
    let source = "fn g() {\n  println(\"g ran\")\n}\n\
                  fn f() {\n  return\n  (g())\n}\n\
                  fn main {\n  f()\n  println(\"done\")\n}\n";
    assert_eq!(return_shapes(source), vec![false]);
    assert_eq!(
        run_ok(source),
        "done\n",
        "the call is unreachable after the return, so only `done` prints"
    );
}

#[test]
fn a_comment_after_the_return_does_not_bring_the_next_line_up() {
    // Table row 3: the comment sits on the `return`'s own line, but it is not a
    // token, so the *next token* is still `println` on the following line.
    let source = "fn f() {\n  return // leave here\n  println(1)\n}\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(source), vec![false]);
}

#[test]
fn a_comment_on_its_own_line_leaves_the_return_bare() {
    // The other spelling of row 3: the comment starts the next line, and the
    // line after that carries the expression. Both tokens are past the newline.
    let source = "fn f() {\n  return\n  // leave here\n  println(1)\n}\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(source), vec![false]);
}

#[test]
fn blank_lines_before_an_expression_leave_the_return_bare() {
    // Table row 4. Whitespace is skipped before a token is produced, so the
    // blank lines move `println` to a later line and nothing else changes.
    let source = "fn f() {\n  return\n\n  println(1)\n}\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(source), vec![false]);
}

#[test]
fn a_block_comment_that_carries_a_newline_makes_the_value_start_later() {
    // Table row 5, first half: `skip_whitespace` walks the whole comment, so
    // the token after it is recorded on the line the comment ended on — which
    // for a comment holding a newline is not the `return`'s line.
    let source = "fn f() -> int {\n  return /* one\ntwo */ 42\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(
        return_shapes(source),
        vec![false],
        "the value's first token is genuinely on a later line"
    );
}

#[test]
fn a_block_comment_that_stays_on_one_line_keeps_the_value() {
    // Table row 5, second half: no newline in the comment means no line change,
    // so rule 1 still holds and the row 1 behaviour is untouched.
    let source = "fn f() -> int {\n  return /* one */ 42\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(return_shapes(source), vec![true]);
}

#[test]
fn a_closer_on_the_returns_line_is_still_a_bare_return() {
    // Table row 8, and the `}` entry of row 6 — the same shape. Rule 2 rejects
    // the closer whatever line it is on, so rule 1 changes nothing here.
    let source = "fn f() {\n  println(1)\n  return }\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(source), vec![false]);
    assert_eq!(run_ok(source), "1\n");
}

#[test]
fn a_semicolon_after_a_return_is_bare_on_any_line() {
    // Row 6: `;` is an optional terminator everywhere in the grammar and is on
    // rule 2's list, so the line it sits on cannot turn it into a value.
    let same_line = "fn f() {\n  return;\n}\nfn main {\n  f()\n}\n";
    let next_line = "fn f() {\n  return\n  ;\n}\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(same_line), vec![false]);
    assert_eq!(return_shapes(next_line), vec![false]);
}

#[test]
fn a_statement_keyword_after_a_return_is_bare_on_its_own_line() {
    // Row 6: `let` is on rule 2's list, and rule 1 is a conjunction — the
    // keyword's line is never consulted. Same-line and next-line spellings
    // agree, which is what "whatever line it is on" claims.
    let same_line = "fn f() {\n  return let x = 1\n  println(x)\n}\nfn main {\n  f()\n}\n";
    let next_line = "fn f() {\n  return\n  let x = 1\n  println(x)\n}\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(same_line), vec![false]);
    assert_eq!(return_shapes(next_line), vec![false]);
}

#[test]
fn punctuation_that_can_only_follow_something_is_still_rejected() {
    // Row 6's `,` and `:` have no valid program around them — before the rule
    // rule 2 made the `return` bare and the stray token was then an error, and
    // after it the conjunction comes to the same place. The rejection is the
    // unchanged behaviour, so it is what is pinned.
    let message = parse_error("fn f() {\n  return ,\n}\nfn main {\n  f()\n}\n");
    assert!(
        message.contains("Unexpected"),
        "the comma is still an error rather than a swallowed token: {message}"
    );
}

#[test]
fn a_return_at_end_of_file_is_bare_and_the_missing_closer_is_reported() {
    // Table row 7. `starts_expression` rejects `EOF`, and with no newline after
    // the `return` rule 1 accepts — so both routes arrive at bare, and what a
    // reader sees is the unclosed body rather than anything rule 1 could have
    // decided differently. No trailing newline is deliberate: it is the row.
    let message = parse_error("fn f() {\n  println(1)\n  return");
    assert!(
        message.contains('}') || message.contains("closing"),
        "the file ends at the return, so the missing '}}' is what is left: {message}"
    );
}

#[test]
fn a_value_that_wraps_from_the_returns_line_is_valued() {
    // Table row 9 — the whole answer to how a multiline value is written: only
    // the first token's line is tested, and the continuation is unconstrained.
    // `return add(` puts `add` on the `return`'s line; the arguments below it
    // are past rule 1's reach because it never looks at them.
    let source = "fn add(a, b) {\n  return a + b\n}\n\
                  fn f() {\n  return add(\n    1,\n    2\n  )\n}\n\
                  fn main {\n  println(f())\n}\n";
    assert_eq!(
        return_shapes(source),
        vec![true, true],
        "both returns have a value whose first token is on the return's line"
    );
    assert_eq!(run_ok(source), "3\n");
}

// ------------------------------- the five required regression tests

#[test]
fn a_call_written_after_a_bare_return_does_not_run() {
    // Required regression one, and the finding that made §1.2 the most
    // important one: an unannotated function where nothing else can catch the
    // statement being swallowed. The parse used to be `return println("after")`
    // and `after` printed; now the call is a statement after a return that has
    // already left, so only `done` is printed.
    let source = "fn f() {\n  return\n  println(\"after\")\n}\n\
                  fn main {\n  f()\n  println(\"done\")\n}\n";
    assert_eq!(
        run_ok(source),
        "done\n",
        "the statement the author wrote as dead code must not run"
    );
}

#[test]
fn a_literal_on_the_line_after_a_return_is_not_taken_as_its_value() {
    // Required regression two. The literal is the shape rule 1 removes: it can
    // begin an expression, so only the line condition separates a bare return
    // with a stray statement from `return 42` — and in an annotated function
    // the Void answer is how that difference reaches a reader.
    let source = "fn f() -> int {\n  return\n  42\n}\nfn main {\n  println(f())\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("declared to return Int but returns Void"),
        "the literal became a statement, so the return carries nothing: {message}"
    );
}

#[test]
fn a_let_on_the_line_after_a_return_leaves_it_bare() {
    // Required regression four — unchanged, and here only because `let` is on
    // rule 2's list. Rule 1 did not need to exist for this shape; the runtime
    // half (nothing after the return prints) is
    // `bare_return.rs::a_bare_return_ends_the_path_so_what_follows_is_unreachable`.
    let source = "fn f() {\n  return\n  let x = 1\n  println(x)\n}\nfn main {\n  f()\n}\n";
    assert_eq!(return_shapes(source), vec![false]);
}

#[test]
fn a_call_on_the_line_after_an_int_return_is_rejected_as_a_bare_return() {
    // Required regression five: `fn f() -> int { return \n println(1) }`. The
    // message is about the return carrying nothing, which is now true of the
    // return the programmer wrote rather than of a parse that swallowed the
    // call — the same diagnostic §1.2's *Current* section shows naming the
    // wrong thing.
    //
    // The parse is asserted first because the diagnostic alone cannot tell the
    // two apart: swallowed, the statement parses as `return println(1)` — a
    // call returning nothing — and the checker rejects *that* with the same
    // Void words. What rule 1 changed here is which program was parsed, so the
    // AST is where the difference is, and the message is what a reader sees.
    let source = "fn f() -> int {\n  return\n  println(1)\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(
        return_shapes(source),
        vec![false],
        "the call is a statement after the return, not the return's value"
    );
    let message = rejection(source);
    assert!(
        message.contains("declared to return Int but returns Void"),
        "the call is a statement after a bare return: {message}"
    );
}
