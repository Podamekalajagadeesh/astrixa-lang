//! `match` arms: what a body leaves for the arm's result slot to store.
//!
//! A `match` lowers to an if/else chain, and each arm stores its body's value
//! into one result slot. That assumed every arm body leaves a value, and most do
//! — but a void call leaves nothing, so the store had no operand.
//!
//! `match x { 2 => println(1) }` compiled, reported success, and produced a
//! module that no WebAssembly assembler accepts: "type mismatch in local.set,
//! expected [i32] but got []". The error named a local rather than the `match`,
//! so it read as a codegen fault rather than a program that had been wrongly
//! accepted.
//!
//! Nothing caught it because nothing tested a `match` at all. `match` parses,
//! lowers, and appeared in documentation, with zero coverage in
//! `compiler/tests/`.
//!
//! One case is still wrong and is pinned here rather than left to be
//! rediscovered: an arm whose body is *text* leaves two values, and one is
//! stored. See `a_text_arm_still_produces_a_module_that_does_not_validate`.

use wasmi::{Caller, Engine, Linker, Module, Store};
use wasmparser::{Validator, WasmFeatures};

#[derive(Default)]
struct HostState {
    output: String,
}

/// Compile, instantiate and run `main`, returning everything printed.
fn run(source: &str) -> String {
    let wat = astrixa::pipeline::compile_to_wat(source, None)
        .unwrap_or_else(|e| panic!("compilation failed: {e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat)
        .unwrap_or_else(|e| panic!("generated WAT did not encode: {e}\n--- wat ---\n{wat}"));

    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should compile");

    let mut store = Store::new(&engine, HostState::default());
    let mut linker = <Linker<HostState>>::new(&engine);

    linker
        .func_wrap(
            "env",
            "println_int",
            |mut c: Caller<'_, HostState>, v: i32| {
                c.data_mut().output.push_str(&v.to_string());
                c.data_mut().output.push('\n');
            },
        )
        .expect("println_int should register");

    linker
        .func_wrap(
            "env",
            "println_str",
            |mut c: Caller<'_, HostState>, ptr: i32, len: i32| {
                let text = read_text(&c, ptr, len);
                c.data_mut().output.push_str(&text);
                c.data_mut().output.push('\n');
            },
        )
        .expect("println_str should register");

    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate against the provided imports");

    instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("module should export main")
        .call(&mut store, ())
        .expect("main should run to completion");

    store.data().output.clone()
}

/// Read `len` bytes of UTF-8 at `ptr` out of the module's exported memory.
fn read_text(caller: &Caller<'_, HostState>, ptr: i32, len: i32) -> String {
    let Some(wasmi::Extern::Memory(memory)) = caller.get_export("memory") else {
        panic!("module did not export its memory as a memory");
    };
    let bytes = memory.data(caller);
    let start = (ptr as usize).min(bytes.len());
    let end = start.saturating_add(len as usize).min(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

#[test]
fn a_void_call_as_an_arm_body_runs() {
    // The bug, as a behaviour: the first arm is taken, and the module assembles,
    // runs, and prints the right thing.
    let output = run(r#"
        fn main {
            let x = 2
            match x {
                2 => println(20)
                _ => println(99)
            }
        }
        "#);
    assert_eq!(output, "20\n");
}

#[test]
fn a_void_call_in_the_fallthrough_position_runs() {
    // The other side, which the first test cannot reach: no arm matches, so the
    // catch-all's body is what is stored.
    let output = run(r#"
        fn main {
            let x = 7
            match x {
                2 => println(20)
                _ => println(99)
            }
        }
        "#);
    assert_eq!(output, "99\n");
}

#[test]
fn every_arm_being_void_still_runs() {
    // No catch-all, so the chain ends on an `if` with no `else` and the result
    // slot is never written. The zero is pushed per arm rather than once before
    // the chain, so a slot left unwritten is still a slot with nothing in it —
    // the module is valid and prints, which is what a statement-position
    // `match` is for.
    let output = run(r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                2 => println(2)
            }
        }
        "#);
    assert_eq!(output, "1\n");
}

#[test]
fn a_match_used_for_its_value_is_unchanged() {
    // The counterpart: an arm that produces a value still stores that value, not
    // a zero. If the fix had pushed a zero unconditionally this would read 0.
    let output = run(r#"
        fn main {
            let y = 7
            let z = match y {
                7 => 111
                _ => 222
            }
            println(z)
        }
        "#);
    assert_eq!(output, "111\n");
}

#[test]
fn a_void_arm_and_a_value_arm_can_be_mixed() {
    // Nothing requires the arms to agree, because a `match` in statement
    // position discards its result either way. Both halves are exercised here so
    // a fix that only handled the all-void case would show up.
    let output = run(r#"
        fn main {
            let x = 2
            let y = 0
            match x {
                2 => println(20)
                _ => println(99)
            }
            let v = match y {
                0 => 5
                _ => 6
            }
            println(v)
        }
        "#);
    assert_eq!(output, "20\n5\n");
}

#[test]
fn a_nested_match_with_void_arms_runs() {
    // The inner `match` leaves a zero of its own, so the outer arm has something
    // to store. If the inner one had left nothing, this would be the original
    // bug one level down.
    let output = run(r#"
        fn main {
            let x = 1
            match x {
                1 => match x {
                    1 => println(10)
                    _ => println(11)
                }
                _ => println(20)
            }
        }
        "#);
    assert_eq!(output, "10\n");
}

#[test]
fn a_text_arm_still_produces_a_module_that_does_not_validate() {
    // The remaining case, in the same construct and for the same reason: an arm
    // body that leaves *two* values rather than none. A string literal is a
    // `(ptr, len)` pair, and the result slot stores one of them, so the other is
    // left on the stack at the end of the branch and the module does not
    // assemble.
    //
    // This is pinned rather than left to be found again, and it is a
    // characterisation test: it asserts what the compiler currently does, so it
    // will start failing when the behaviour is fixed. That is the point — a fix
    // should have to come here and say what changed.
    //
    // It is the same limitation a string local has (`let s = "hi"` also stores
    // one value of a pair), and the honest fix is one question for both: how many
    // values does an expression leave, and what should happen to the extras.
    let wat = astrixa::pipeline::compile_to_wat(
        "fn main {\n  let x = 2\n  match x {\n    2 => \"hi\"\n    _ => \"no\"\n  }\n  println(1)\n}\n",
        None,
    )
    .expect("this still compiles; the module is what is wrong");

    let wasm = wat::parse_str(&wat).expect("WAT should encode");
    let validated = Validator::new_with_features(WasmFeatures::all()).validate_all(&wasm);
    assert!(
        validated.is_err(),
        "a text arm leaves a value on the stack. If this is now passing, the fix landed \
         and this test should be replaced with one asserting the module runs."
    );
}
