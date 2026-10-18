//! `else if` chains.
//!
//! `if a { ... } else if b { ... } else { ... }` was a syntax error — the `else`
//! branch demanded `{` and reported "Expected '{' after else" — so the only way
//! to write a three-way branch was the nested `else { if ... }` form.
//! `docs/STATUS_REFERENCE.md` called this out as missing sugar; the v0.1.0
//! changelog claimed it existed.
//!
//! It is a parser desugar, not a new AST form: after `else`, an `if` is parsed
//! as a statement and becomes the else body's single statement. Nothing
//! downstream sees a shape it did not already answer for, which is what lets
//! the return-path analysis, lowering and codegen keep treating a nested `if`
//! inside an `else` exactly as they did — a chain inherits their behaviour
//! rather than needing a second implementation of it.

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

/// Compile, validate, instantiate in `wasmi`, and call `main`.
fn run(source: &str) -> Result<RunOutcome, String> {
    let wat = astrixa::pipeline::compile_to_wat(source, Some("else_if.ax"))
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

/// Compile and validate, asserting the module is one the validator accepts.
#[track_caller]
fn compiles_and_validates(source: &str) {
    let wat = astrixa::pipeline::compile_to_wat(source, Some("else_if.ax"))
        .unwrap_or_else(|e| panic!("should compile: {e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat).expect("the generated WAT should parse");
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .expect("the generated module should validate");
}

/// The syntax error a rejected program produces, as one string.
#[track_caller]
fn syntax_rejection(source: &str) -> String {
    astrixa::pipeline::compile_to_wat(source, Some("else_if.ax"))
        .expect_err("this program should be rejected")
        .to_string()
}

// ------------------------------------------------- accepted

#[test]
fn a_three_way_chain_selects_each_branch() {
    let source = "fn f(x) -> int {\n  if x == 1 {\n    return 10\n  } else if x == 2 {\n    return 20\n  } else {\n    return 30\n  }\n}\n\
                  fn main {\n  println(f(1))\n  println(f(2))\n  println(f(3))\n}\n";
    assert_eq!(run_ok(source), "10\n20\n30\n");
}

#[test]
fn a_four_way_chain_selects_each_branch() {
    let source = "fn f(x) -> int {\n  if x == 1 { return 1 }\n  else if x == 2 { return 2 }\n  else if x == 3 { return 3 }\n  else { return 4 }\n}\n\
                  fn main {\n  println(f(1))\n  println(f(2))\n  println(f(3))\n  println(f(9))\n}\n";
    assert_eq!(run_ok(source), "1\n2\n3\n4\n");
}

#[test]
fn a_chain_runs_statements_in_the_branch_it_takes() {
    let source = "fn main {\n  let n = 2\n  if n == 1 {\n    println(1)\n  } else if n == 2 {\n    println(2)\n  } else if n == 3 {\n    println(3)\n  } else {\n    println(4)\n  }\n}\n";
    assert_eq!(run_ok(source), "2\n");
}

#[test]
fn a_chain_with_an_empty_final_branch_is_accepted() {
    // Written without a return annotation, because an empty `else { }` is a
    // path off the end of the body and RFC 0008's all-paths rule correctly
    // refuses that against `-> int`. What this pins is that the empty branch
    // *parses* as part of a chain.
    let source = "fn main {\n  let x = 1\n  if x == 1 {\n    println(10)\n  } else if x == 2 {\n    println(20)\n  } else {\n  }\n}\n";
    assert_eq!(run_ok(source), "10\n");
}

#[test]
fn the_nested_else_block_form_still_works() {
    // The spelling `else if` replaces must keep working unchanged: this is the
    // exact source that was the only way to write a three-way branch.
    let source = "fn f(x) -> int {\n  if x == 1 {\n    return 10\n  } else {\n    if x == 2 {\n      return 20\n    } else {\n      return 30\n    }\n  }\n}\n\
                  fn main {\n  println(f(1))\n  println(f(2))\n  println(f(3))\n}\n";
    assert_eq!(run_ok(source), "10\n20\n30\n");
}

#[test]
fn both_spellings_produce_valid_modules() {
    compiles_and_validates(
        "fn main {\n  if 1 { println(1) } else if 2 { println(2) } else { println(3) }\n}\n",
    );
    compiles_and_validates(
        "fn main {\n  if 1 { println(1) } else { if 2 { println(2) } else { println(3) } }\n}\n",
    );
}

#[test]
fn a_chain_guarantees_a_return_for_return_path_analysis() {
    // Every arm of the chain returns, so the function cannot fall off its end.
    // The desugar is what makes this work: the nested `if` inside an `else`
    // already had the rule, and the chain is that shape.
    let source = "fn f(x) -> int {\n  if x == 1 { return 1 }\n  else if x == 2 { return 2 }\n  else { return 3 }\n}\n\
                  fn main {\n  println(f(9))\n}\n";
    assert_eq!(run_ok(source), "3\n");
}

#[test]
fn a_chain_missing_the_final_else_does_not_guarantee_a_return() {
    // Without a final `else`, the last condition being false is a path off the
    // end — the same rule an `if` with no `else` has.
    let source = "fn f(x) -> int {\n  if x == 1 { return 1 }\n  else if x == 2 { return 2 }\n}\n\
                  fn main {\n  println(f(9))\n}\n";
    let message = astrixa::pipeline::compile_to_wat(source, Some("else_if.ax"))
        .expect_err("a chain with no final else cannot promise a return")
        .to_string();
    assert!(
        message.contains("not every path through its body returns"),
        "the all-paths rule must see through the desugar: {message}"
    );
}

#[test]
fn a_chain_with_an_empty_final_else_does_not_guarantee_a_return() {
    // An `else { }` is present but returns nothing, so it is the same gap as
    // no `else` at all. Pinned because the desugar is what makes the nested
    // `if` answer for it, and a regression there would silently let this
    // compile to a fabricated 0.
    let source = "fn f(x) -> int {\n  if x == 1 { return 1 }\n  else if x == 2 { return 2 }\n  else { }\n}\n\
                  fn main {\n  println(f(9))\n}\n";
    let message = astrixa::pipeline::compile_to_wat(source, Some("else_if.ax"))
        .expect_err("an empty else promises nothing")
        .to_string();
    assert!(
        message.contains("not every path through its body returns"),
        "the all-paths rule must see through the desugar: {message}"
    );
}

// ------------------------------------------------- rejected

#[test]
fn an_else_followed_by_something_that_is_not_a_block_or_if_is_rejected() {
    let message = syntax_rejection("fn main {\n  if 1 { println(1) } else 2 { println(2) }\n}\n");
    assert!(
        message.contains("Expected '{' or 'if' after else"),
        "the message should name both spellings: {message}"
    );
}

#[test]
fn an_unclosed_chain_body_is_rejected() {
    let message = syntax_rejection("fn main {\n  if 1 { println(1) } else if 2 { println(2)\n}\n");
    assert!(
        message.contains("Expected '}'") || message.contains("Expected '{'"),
        "a truncated chain reports where it stopped: {message}"
    );
}

#[test]
fn a_chain_missing_its_condition_is_rejected() {
    let message = syntax_rejection("fn main {\n  if 1 { println(1) } else if { println(2) }\n}\n");
    assert!(
        message.contains("expression") || message.contains("Expected"),
        "an else if with no condition is still a syntax error: {message}"
    );
}
