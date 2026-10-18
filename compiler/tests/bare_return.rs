//! Bare `return`: `return` with no value.
//!
//! A `return` with nothing to return was a syntax error — `parser.rs` called
//! `parse_expression` unconditionally and reported the *closing brace* as the
//! unexpected token ("Unexpected token 'RBrace' in expression"), so an early
//! return in a procedure had no spelling at all. `StmtKind::Return` now carries
//! an `Option<Expr>`, and this file pins the whole path: the parser accepts it,
//! the checker treats it as a `Void` return, lowering pads the `return` with
//! the `i32` every generated `(result i32)` function owes the validator, and
//! the module both validates and *behaves* — which is the half a parse test
//! cannot reach.
//!
//! The rule the checker has to hold, and the reason `Void` is recorded rather
//! than the statement skipped: a bare `return` still ends the path, and it
//! still has to be measured against a declared return type. `fn f() -> int {
//! return }` must be an error, not a function that silently hands back the
//! fabricated `0` a body gets when it falls off its end.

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

/// Everything one run leaves behind: what it printed, and the trap if the call
/// did not return.
struct RunOutcome {
    output: String,
    trap: Option<String>,
}

/// Compile `source`, validate the module, instantiate it in `wasmi` with the
/// print/panic host functions, and call `main`.
///
/// Validation is not optional and not delegated to `wat2wasm`: `wat::parse_str`
/// only encodes, so the operand-stack check that a `return` needs something to
/// return happens in `wasmparser::Validator` here.
fn run(source: &str) -> Result<RunOutcome, String> {
    let wat = astrixa::pipeline::compile_to_wat(source, Some("bare_return.ax"))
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
    astrixa::pipeline::compile_to_wat(source, Some("bare_return.ax"))
        .expect_err("this program should be rejected")
        .to_string()
}

// ------------------------------------------------- accepted: bare return runs

#[test]
fn a_bare_return_at_the_end_of_a_body_compiles_and_runs() {
    let source = "fn f() {\n  println(1)\n  return\n}\nfn main {\n  f()\n  println(0)\n}\n";
    let output = run_ok(source);
    assert_eq!(
        output, "1\n0\n",
        "the bare return leaves f after printing 1, so main's 0 follows it"
    );
}

#[test]
fn a_bare_return_terminates_an_early_return_branch() {
    // The case the old parser had no spelling for. `f(1)` returns before the
    // `println`; `f(0)` falls through to it.
    let source = "fn f(c) {\n  if c {\n    return\n  }\n  println(1)\n}\n\
                  fn main {\n  f(1)\n  f(0)\n  println(2)\n}\n";
    let output = run_ok(source);
    assert_eq!(
        output, "1\n2\n",
        "the early return must skip the println, and the fall-through must not"
    );
}

#[test]
fn a_bare_return_accepts_a_semicolon() {
    // `;` is an optional terminator everywhere else in the grammar, so it is
    // one here too rather than a token that turns the return into a valued one.
    let source = "fn f() {\n  println(1);\n  return;\n}\nfn main {\n  f()\n  println(2)\n}\n";
    let output = run_ok(source);
    assert_eq!(output, "1\n2\n");
}

#[test]
fn a_bare_return_ends_the_path_so_what_follows_is_unreachable() {
    // `return` then `let x = 1` on the next line is a bare return followed by
    // a dead statement, not `return x`. Nothing below the return runs.
    let source =
        "fn f() {\n  return\n  let x = 1\n  println(x)\n}\nfn main {\n  f()\n  println(2)\n}\n";
    let output = run_ok(source);
    assert_eq!(
        output, "2\n",
        "the statements after the bare return are unreachable and must not print"
    );
}

#[test]
fn a_bare_return_inside_a_nested_if_still_returns() {
    let source = "fn f(c) {\n  if c {\n    if c > 1 {\n      return\n    }\n  }\n  println(1)\n}\n\
                  fn main {\n  f(2)\n  f(1)\n}\n";
    let output = run_ok(source);
    assert_eq!(
        output, "1\n",
        "f(2) leaves at the inner return; f(1) reaches the println"
    );
}

// ------------------------------------------------- valued returns unchanged

#[test]
fn a_valued_return_is_unaffected() {
    let source = "fn f() -> int {\n  return 42\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(run_ok(source), "42\n");
}

#[test]
fn a_void_expression_returned_from_a_void_function_still_runs() {
    // `return g()` where g is void is the spelling a bare return made
    // unnecessary but not wrong. Lowering pads it the same way.
    let source =
        "fn g() {\n  println(9)\n}\nfn f() {\n  return g()\n}\nfn main {\n  f()\n  println(0)\n}\n";
    assert_eq!(run_ok(source), "9\n0\n");
}

// ------------------------------------------------- rejected: declared non-void

#[test]
fn a_bare_return_cannot_fill_a_declared_int_return() {
    // The rule that makes bare `return` safe to add. Skipping the statement in
    // the collector would leave `returns` empty, and the "never returns a
    // value" branch only fires when the body also fails the all-paths check —
    // so this would have compiled to a fabricated 0. Recorded as Void, the
    // declared-type comparison names it.
    let source = "fn f() -> int {\n  return\n}\nfn main {\n  println(f())\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("declared to return Int but returns Void"),
        "the declaration is the rule that describes this: {message}"
    );
}

#[test]
fn a_bare_return_on_one_path_of_a_declared_int_function_is_still_an_error() {
    let source = "fn f(c) -> int {\n  if c {\n    return\n  }\n  return 1\n}\nfn main {\n  println(f(1))\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("declared to return Int but returns Void"),
        "an early return carries no value either: {message}"
    );
}

#[test]
fn a_bare_return_against_a_declared_string_return_is_rejected() {
    let source = "fn f() -> string {\n  return\n}\nfn main {\n  println(f())\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("declared to return String but returns Void"),
        "the same rule for any declared type: {message}"
    );
}

#[test]
fn mixing_a_bare_return_with_a_valued_one_in_an_unannotated_function_is_inconsistent() {
    // Not a new rule: an unannotated function whose `return`s disagree has
    // always been rejected, and a void-valued return already counted as one of
    // the disagreeing answers — `return g()` next to `return 7` says
    // "inconsistent return types" today, with `g` void. A bare `return` is the
    // same answer that `return g()` gave, so it is refused the same way rather
    // than inventing a second meaning for a function with no annotation to
    // settle the question.
    //
    // The alternative — inferring `Int` and letting the bare return through —
    // is the fabricated-0 failure this analysis exists to prevent: `f(1)` would
    // hand a caller the padding zero the body gets when it falls off its end.
    let source =
        "fn f(c) {\n  if c {\n    return\n  }\n  return 7\n}\nfn main {\n  println(f(0))\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("inconsistent return types"),
        "a void answer and a valued answer have never agreed: {message}"
    );
}

#[test]
fn an_unannotated_function_of_only_bare_returns_is_inferred_void() {
    // The consistent half of the same rule. Nothing but bare returns means
    // nothing but Void, so there is nothing to disagree with.
    let source =
        "fn f(c) {\n  if c {\n    return\n  }\n  return\n}\nfn main {\n  f(1)\n  println(0)\n}\n";
    assert_eq!(run_ok(source), "0\n");
}

#[test]
fn a_bare_return_is_fine_for_a_void_annotation_were_void_writable() {
    // `-> void` is not a name a program may write (`Type::parse_annotation`
    // turns it into an unresolved record), so this asserts the *unknown type*
    // error and not a return mismatch — the pair of complaints the cascade fix
    // collapsed into one. See `diagnostic_quality.rs`.
    let message = rejection("fn f() -> void {\n  return\n}\nfn main {\n  f()\n}\n");
    assert!(
        message.contains("unknown type 'void' in return type of 'f'"),
        "the unwritable annotation is the only complaint: {message}"
    );
    assert!(
        !message.contains("declared to return void"),
        "the body must not be measured against a name that does not resolve: {message}"
    );
}
