//! Task 12: return-path analysis, checked against the Wasm it promises about.
//!
//! [`statements_return`] answers one question — can control reach the end of a
//! declared function's body without returning? — and lowering appends
//! `i32.const 0; return` to any function whose last instruction is not a
//! return. A wrong *yes* from the analysis is therefore a silent `0` handed to
//! a caller who was promised something else; a wrong *no* is a correct program
//! rejected. Both halves are pinned here, and the accepted half is pinned by
//! **running** the module in `wasmi` rather than by inspecting the WAT: the
//! try/catch rule in particular was rewritten after an execution probe showed
//! a `return` inside a try body does return, which the old rule denied.
//!
//! The constructs, and what each is credited with:
//!
//! * `return` — always.
//! * `if` with an `else` — when both arms return.
//! * a bare sequence — when some statement in it returns (later statements
//!   are unreachable and not examined).
//! * `panic(...)` — the codegen emits `call $panic; unreachable`, so control
//!   cannot continue whatever the host does. `exit` earns no credit: its host
//!   import has no `unreachable`, so at the Wasm level the call returns.
//! * `try` — with what its *try body* guarantees. The construct itself is now
//!   rejected at type-check time (RFC 0011 §4.3), so no program reaches
//!   lowering with one; the rule still runs while a rejected program's bodies
//!   are checked and decides which return-path questions get asked of it. The
//!   catch body is unreachable (lowering branches past it; panics trap with no
//!   handler), so it is credited with nothing.
//! * `while` / the `for` desugaring's `Block` around a loop — nothing: a loop
//!   may run zero times, and proving `while true` unbreakable is a claim this
//!   analysis does not make (pinned as a staying-rejected limitation below).
//! * `if` without `else`, nested `fn`, `break`, `continue`, plain statements
//!   — nothing.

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

/// What one execution leaves behind: everything printed, and the trap if the
/// call did not return.
#[derive(Debug)]
struct RunOutcome {
    output: String,
    trap: Option<String>,
}

/// Compile `source`, validate the module, instantiate it in `wasmi` with the
/// print/panic host functions, and call `main`.
///
/// Rejection comes back as an error string rather than a panic so a test can
/// assert both directions — the accepted programs run, the rejected ones do
/// not compile — from the same entry point.
fn run(source: &str) -> Result<RunOutcome, String> {
    let wat = astrixa::pipeline::compile_to_wat(source, Some("return_paths.ax"))
        .map_err(|e| format!("REJECTED: {}", e.to_string().replace('\n', " | ")))?;
    let wasm = wat::parse_str(&wat).expect("the generated WAT should encode");
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .map_err(|e| format!("ACCEPTED but INVALID: {e}"))?;

    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should compile");
    let mut store = Store::new(
        &engine,
        HostState {
            output: String::new(),
        },
    );
    let mut linker = <Linker<HostState>>::new(&engine);
    linker
        .func_wrap(
            "env",
            "print_int",
            |mut caller: Caller<'_, HostState>, v: i32| {
                caller.data_mut().output.push_str(&v.to_string());
            },
        )
        .expect("print_int should register");
    linker
        .func_wrap(
            "env",
            "println_int",
            |mut caller: Caller<'_, HostState>, v: i32| {
                caller.data_mut().output.push_str(&v.to_string());
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_int should register");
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
    // The real runtime aborts; returning is safe because codegen emits
    // `unreachable` straight after the call, which is the fact the
    // all-paths rule's `panic` credit rests on — this harness executes
    // that same module, so the trap here is the trap in production.
    linker
        .func_wrap("env", "panic", |_ptr: i32| {})
        .expect("panic should register");
    // These tests check control flow, not gas accounting.
    linker
        .func_wrap("env", "gas_charge", |_amount: i32| {})
        .expect("gas_charge should register");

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

/// The outcome of a run that must trap, asserting it did — with whatever it
/// printed on the way, which is usually the point.
fn run_trap(source: &str) -> RunOutcome {
    let outcome = run(source).unwrap_or_else(|e| panic!("should compile: {e}"));
    if outcome.trap.is_none() {
        panic!(
            "main was expected to trap but ran to completion\n--- output ---\n{}\n--- source ---\n{source}",
            outcome.output
        );
    }
    outcome
}

/// The type error a rejected program produces, as one string.
fn rejection(source: &str) -> String {
    run(source).expect_err("this program should be rejected at type checking")
}

// --------------------------------------------- panic: the unreachable credit

#[test]
fn a_panic_arm_returns_on_every_path_and_the_other_arm_still_returns() {
    // Pre-fix this was rejected "not every path through its body returns" —
    // the analysis gave the `panic` arm no credit even though its lowering
    // ends in `unreachable` and cannot fall through. Now the module runs:
    // `f(0)` takes the else arm and prints 1; `f(1)` panics and traps after
    // the 1 is already on the way out.
    let source = "fn f(c: int) -> int {\n  if c {\n    panic(\"boom\")\n  } else {\n    return 1\n  }\n}\nfn main {\n  println(f(0))\n  println(f(1))\n}\n";
    let outcome = run_trap(source);
    assert_eq!(
        outcome.output, "1\n",
        "the returning arm runs before the panicking one traps"
    );
}

#[test]
fn a_panic_arm_mixed_with_a_plain_return_in_a_nested_if() {
    // The same credit through two levels: the inner if's arms are a return
    // and a panic, so the inner if returns on every path, so the outer then
    // arm does, so the outer if does.
    let source = "fn f(c: int, d: int) -> int {\n  if c {\n    if d {\n      return 1\n    } else {\n      panic(\"no\")\n    }\n  } else {\n    return 2\n  }\n}\nfn main {\n  println(f(1, 1))\n  println(f(0, 0))\n}\n";
    assert_eq!(run_ok(source), "1\n2\n");
}

#[test]
fn a_function_whose_every_arm_panics_is_accepted_and_traps() {
    // No `return` anywhere, so the body's inference is Void — but the
    // all-paths rule is satisfied by the panics, and the *declared* type is
    // what callers are told (the Void inference must not leak as "got Void"
    // the way it did pre-fix, where this program produced a second error at
    // `println(f(0))` about a value f was never said to have).
    let source = "fn f(c: int) -> int {\n  if c {\n    panic(\"a\")\n  } else {\n    panic(\"b\")\n  }\n}\nfn main {\n  println(f(0))\n}\n";
    let outcome = run_trap(source);
    assert_eq!(
        outcome.output, "",
        "the panicking call produces no output before the trap"
    );
}

#[test]
fn a_caller_of_a_panic_only_function_is_told_the_declared_type() {
    // The other half of the previous test's fix: `let x = f()` used to be
    // rejected because the empty inference (Void) was re-registered as the
    // function's type. The declaration is the honest answer — the function
    // hands back what it promised or traps — and the program compiles; the
    // run below traps because f's body always panics, which is the runtime
    // truth the type no longer contradicts.
    let source =
        "fn f() -> int {\n  panic(\"always\")\n}\nfn main {\n  let x = f()\n  println(x)\n}\n";
    let outcome = run_trap(source);
    assert_eq!(outcome.output, "", "f traps before x can be printed");
}

#[test]
fn a_panic_before_a_return_after_the_if_is_accepted() {
    // The control-flow shape that worked even before the panic credit — the
    // `return` after the `if` is the guarantee — pinned so it keeps working
    // and so the executed values are the declared ones.
    let source = "fn f(c: int) -> int {\n  if c {\n    panic(\"boom\")\n  }\n  return 1\n}\nfn main {\n  println(f(0))\n}\n";
    assert_eq!(run_ok(source), "1\n");
}

#[test]
fn an_annotated_function_that_only_ever_panics_is_accepted() {
    // Sole statement: the body returns on every path because it never reaches
    // the end of anything — it traps. Pre-fix: "its body never returns a
    // value". The call site below is untouched by f, so the module runs.
    let source = "fn f() -> int {\n  panic(\"always\")\n}\nfn main {\n  println(1)\n}\n";
    assert_eq!(run_ok(source), "1\n");
}

#[test]
fn an_unannotated_function_that_may_fall_off_past_a_panic_is_left_alone() {
    // The procedure exemption still holds: `f(0)` misses the panic, falls off
    // the end, and hands back the fabricated 0 — which is exactly what an
    // unannotated function is allowed to do.
    let source =
        "fn f(c: int) {\n  if c {\n    panic(\"x\")\n  }\n}\nfn main {\n  f(0)\n  println(9)\n}\n";
    assert_eq!(run_ok(source), "9\n");
}

#[test]
fn exit_earns_no_credit() {
    // Unlike `panic`, codegen emits no `unreachable` after the `exit` import:
    // at the Wasm level the call returns, and the fabricated `0` is
    // reachable. The function is rejected, and stays rejected.
    let source = "fn f(c: int) -> int {\n  if c {\n    exit(0)\n  } else {\n    return 1\n  }\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("not every path"),
        "exit is a host call that returns, not a guarantee: {message}"
    );
}

#[test]
fn a_panic_arm_that_can_be_skipped_is_still_a_missing_path() {
    // The credit is for paths that *cannot* fall through. Here the false
    // condition skips the panic and reaches the end of the body, so the
    // function is rejected — "never returns a value", because there is no
    // `return` to name and no all-paths guarantee to fall back on.
    let source =
        "fn f(c: int) -> int {\n  if c {\n    panic(\"x\")\n  }\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("never returns a value"),
        "the skipped panic is the missing guarantee: {message}"
    );
}

// ------------------------------------------------- try: rejected, and what stays

// RFC 0011 §4.3 rejects `try`/`catch` at type-check time, so the three shapes
// below assert the refusal rather than the runtime fact they used to pin:
// `try { return 1 } ...` printed 1, the conditional path printed `1` and `2`,
// and a return in the catch body satisfied nothing. The first is pinned by the
// tests that run the same `return` from a plain body, the second by
// `one_returning_arm_with_a_fallback_executes_both` without a wrapper, and the
// third by the rejection itself — a catch body cannot fail to count as a
// return when the construct cannot exist.

#[test]
fn a_return_inside_a_try_body_is_rejected() {
    // Was `a_return_inside_a_try_body_returns`: what it pinned was that the
    // try body is emitted verbatim, so its `return` executes and `f()` prints
    // 1 — proven by running the module. That fact survives without the
    // wrapper (`statements_after_an_unconditional_return_do_not_execute`
    // runs the same `return` from a plain body); what this shape pins now is
    // that the wrapper itself is refused, so nobody can write it expecting the
    // try to mean something.
    let source = "fn f() -> int {\n  try {\n    return 1\n  } catch(e) {\n    println(e)\n  }\n}\nfn main {\n  println(f())\n}\n";
    let message = rejection(source);
    assert!(
        message
            .contains("try/catch cannot be used: control transfer into `catch` is unimplemented"),
        "§4.3 rejects the construct this used to demonstrate: {message}"
    );
}

#[test]
fn a_conditional_return_inside_a_try_body_with_a_return_after_the_construct() {
    // What this pinned: both executed paths print — `1` through the try
    // body's return, `2` past the construct. Without the wrapper the
    // conditional is an ordinary `if`, and those two paths are exactly what
    // `one_returning_arm_with_a_fallback_executes_both` runs. What is lost is
    // the exact shape: no construct that earns no credit now sits between the
    // conditional and the return after it, so "return after a wrapper the
    // analysis half-trusts" has nothing left to be written against. What the
    // shape pins now is the refusal.
    let source = "fn f(c: int) -> int {\n  try {\n    if c {\n      return 1\n    }\n  } catch(e) {\n    println(e)\n  }\n  return 2\n}\nfn main {\n  println(f(1))\n  println(f(0))\n}\n";
    let message = rejection(source);
    assert!(
        message
            .contains("try/catch cannot be used: control transfer into `catch` is unimplemented"),
        "the wrapper is rejected where it was written: {message}"
    );
}

#[test]
fn a_return_after_a_guaranteed_path_is_unreachable_but_valid() {
    // Rewritten from `a_return_after_a_try_body_that_also_returns_is_unreachable_but_valid`,
    // without `try`, because the property was never about the wrapper: dead code after a guaranteed path compiles, and the dead
    // `return` never runs. The guarantee now comes from an `if`/`else` whose
    // arms both return — the same "control cannot get past it" bar
    // `statements_after_an_unconditional_return_do_not_execute` and
    // `dead_code_after_a_fully_returning_if_does_not_execute` meet with a
    // dead `println` where this one meets a dead `return`.
    let source = "fn f(c: int) -> int {\n  if c {\n    return 1\n  } else {\n    return 2\n  }\n  return 9\n}\nfn main {\n  println(f(0))\n}\n";
    assert_eq!(
        run_ok(source),
        "2\n",
        "the unreachable second return never runs"
    );
}

#[test]
fn a_return_only_in_the_catch_body_is_rejected() {
    // Was `a_return_only_in_the_catch_body_is_not_a_return`: it pinned that the
    // catch body is unreachable, so a function whose only return sits there
    // fell off the end at runtime and was rejected at compile time by the
    // all-path rule. The rejection is a stronger statement of the same fact —
    // the construct never compiles, so the return inside it can never be
    // counted, or not counted, by anything. The all-path rule itself is
    // unchanged and still refuses the same shape without the wrapper
    // (`an_if_without_an_else_is_not_a_return`).
    let source = "fn f(n: int) -> int {\n  try {\n    println(n)\n  } catch(e) {\n    return 0\n  }\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);
    assert!(
        message
            .contains("try/catch cannot be used: control transfer into `catch` is unimplemented"),
        "§4.3 is the answer this shape gets now: {message}"
    );
}

// -------------------------------------------- loops: zero times is a path

#[test]
fn a_for_loop_that_may_run_zero_times_is_not_a_return() {
    // The desugared `for` is a `Block` around a `while`; the `while` may not
    // run, so the function may fall off the end — rejected, not executed.
    let source =
        "fn f() -> int {\n  for i in 0..0 {\n    return 1\n  }\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("not every path"),
        "a for loop may run zero times: {message}"
    );
}

#[test]
fn a_for_loop_with_a_return_after_it_executes_both_paths() {
    // The accepted shape, executed: zero trips takes the fallback, three
    // trips returns the first index — which is 0, a real value and not the
    // fabricated one, pinned by the 99 next to it.
    let source = "fn f(n: int) -> int {\n  for i in 0..n {\n    return i\n  }\n  return 99\n}\nfn main {\n  println(f(0))\n  println(f(3))\n}\n";
    assert_eq!(run_ok(source), "99\n0\n");
}

#[test]
fn a_while_with_a_return_after_it_executes_both_paths() {
    let source = "fn f(c: int) -> int {\n  while c {\n    return 1\n  }\n  return 2\n}\nfn main {\n  println(f(1))\n  println(f(0))\n}\n";
    assert_eq!(run_ok(source), "1\n2\n");
}

#[test]
fn a_while_true_whose_loop_may_exit_without_returning_is_rejected() {
    // The documented limitation, pinned as one: `while true` is not treated
    // as infinite, because that would also mean proving the `Break` cannot
    // leave it. This body can fall out of the loop (via `break`) and off the
    // end, so the rejection is correct — and here it is the `if` without an
    // `else` inside the loop that is the escape the analysis sees.
    let source = "fn f(c: int) -> int {\n  while true {\n    if c {\n      return 1\n    }\n  }\n}\nfn main {\n  println(f(1))\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("not every path"),
        "a loop is not credited even when written `while true`: {message}"
    );
}

#[test]
fn a_while_true_left_by_a_break_then_returning_is_accepted() {
    // The other side of the same rule: the loop can be left without
    // returning, so the guarantee comes from the statement after it — and
    // executes.
    let source = "fn f(c: int) -> int {\n  while true {\n    if c {\n      break\n    }\n  }\n  return 7\n}\nfn main {\n  println(f(1))\n}\n";
    assert_eq!(run_ok(source), "7\n");
}

// --------------------------------------------------- branches and sequences

#[test]
fn nested_if_arms_that_all_return_execute_their_values() {
    let source = "fn f(c: int) -> int {\n  if c {\n    if c {\n      return 1\n    } else {\n      return 2\n    }\n  } else {\n    return 3\n  }\n}\nfn main {\n  println(f(1))\n}\n";
    assert_eq!(run_ok(source), "1\n");
}

#[test]
fn an_if_arm_holding_a_for_desugar_is_not_a_return() {
    // The `for` inside the then-arm may run zero times, so the arm does not
    // return on every path, so the `if` does not — even though the else arm
    // returns. Rejected, not executed.
    let source = "fn f(c: int) -> int {\n  if c {\n    for i in 0..3 {\n      return i\n    }\n  } else {\n    return 9\n  }\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("not every path"),
        "a for desugar inside an arm is still a loop: {message}"
    );
}

#[test]
fn an_if_without_an_else_is_not_a_return() {
    let source =
        "fn f(c: int) -> int {\n  if c {\n    return 1\n  }\n}\nfn main {\n  println(1)\n}\n";
    let message = rejection(source);
    assert!(
        message.contains("not every path"),
        "the false condition falls off the end: {message}"
    );
}

#[test]
fn one_returning_arm_with_a_fallback_executes_both() {
    let source = "fn f(c: int) -> int {\n  if c {\n    return 1\n  }\n  return 0\n}\nfn main {\n  println(f(1))\n  println(f(0))\n}\n";
    assert_eq!(run_ok(source), "1\n0\n");
}

#[test]
fn statements_after_an_unconditional_return_do_not_execute() {
    // Dead code after a return: the module is valid, the dead `println` never
    // runs, and the function's value is the live return's.
    let source = "fn f() -> int {\n  return 1\n  println(99)\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(run_ok(source), "1\n");
}

#[test]
fn dead_code_after_a_fully_returning_if_does_not_execute() {
    let source = "fn f(c: int) -> int {\n  if c {\n    return 1\n  } else {\n    return 2\n  }\n  println(99)\n}\nfn main {\n  println(f(0))\n}\n";
    assert_eq!(run_ok(source), "2\n");
}

// --------------------------------------------------- match, void, inference

#[test]
fn a_match_inside_a_return_executes_its_arm() {
    // `match` is an expression, so a whole-match return is one return whose
    // value is the arm's — both arms' values run here.
    let source = "fn f(c: int) -> int {\n  return match c {\n    1 => 10\n    _ => 20\n  }\n}\nfn main {\n  println(f(1))\n  println(f(2))\n}\n";
    assert_eq!(run_ok(source), "10\n20\n");
}

#[test]
fn returning_a_void_user_call_executes_and_hands_back_nothing_useful() {
    // The Task 11 pad, now executed: `return g()` where g is void returns
    // the zero a void function hands back, the caller discards it, and the
    // program continues.
    let source = "fn g() {\n  println(41)\n}\nfn f() {\n  return g()\n}\nfn main {\n  f()\n  println(42)\n}\n";
    assert_eq!(run_ok(source), "41\n42\n");
}

#[test]
fn returning_a_void_builtin_executes_the_same_way() {
    let source = "fn f() {\n  return println(41)\n}\nfn main {\n  f()\n  println(42)\n}\n";
    assert_eq!(run_ok(source), "41\n42\n");
}

#[test]
fn a_declared_record_returning_function_executes() {
    // The declared-check's record path, executed through the field read.
    let source = "struct P {\n  x: int\n}\nfn f() -> P {\n  return P { x: 5 }\n}\nfn main {\n  let p = f()\n  println(p.x)\n}\n";
    assert_eq!(run_ok(source), "5\n");
}

#[test]
fn an_unannotated_function_whose_only_return_is_in_a_for_loop_is_inferred_from_it() {
    // The Task 11 collection gap, executed on the caller's side: the for
    // desugar's return is visible to inference, so `f()` is Int, the call
    // type-checks, and the path that enters the loop returns 7. Before the
    // collection fix this caller was rejected — the inference never saw the
    // return and answered Void.
    let source =
        "fn f() {\n  for i in 0..3 {\n    return 7\n  }\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(run_ok(source), "7\n");

    // The zero-trip path of the same shape: the body never runs, the
    // function falls off the end, and the caller receives the fabricated 0 —
    // which an unannotated function is allowed to hand back.
    let source =
        "fn f() {\n  for i in 0..0 {\n    return 7\n  }\n}\nfn main {\n  println(f())\n}\n";
    assert_eq!(run_ok(source), "0\n");
}
