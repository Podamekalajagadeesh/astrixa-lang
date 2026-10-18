//! Text in a slot: a record field and an array element. RFC 0010.
//!
//! RFC 0009 made text one pointer, and left two refusals standing that argued
//! from the representation it had deleted — a `string` field, and an array
//! literal containing anything but integers. This file is where the programs
//! those refusals used to stop are run, because both halves of the feature fail
//! in the shape this repository has learned to distrust: a module that
//! validates and prints the wrong thing.
//!
//! Two failures are worth naming, because each has a test below:
//!
//! - **The wrong import.** `println(a[0])` chooses between `println_int` and
//!   `println_text` by asking what type the element is. If an index is typed
//!   `Int` while the array holds text, the program prints a pointer as a number
//!   and validates. So the element-type tests print and compare, not just
//!   assemble.
//! - **A stale refusal.** `let a = ["x"]` refused for want of a representation
//!   that RFC 0009 then built. The tests assert the feature *runs*, so the next
//!   person cannot re-add the line beside the feature that makes it needless —
//!   which is what RFC 0009 says happened to the store check in
//!   `string_locals.rs`.
//!
//! The refusals that remain are here too: a literal that mixes types, an array
//! nothing has pinned, and text written where an array of integers is declared.

use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

/// What the host collects: everything the program printed.
#[derive(Default)]
struct HostState {
    output: String,
}

/// Read a NUL-terminated string out of the module's memory.
fn c_string(caller: &Caller<'_, HostState>, ptr: i32) -> String {
    let memory = match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };
    let bytes = memory.data(caller);
    let start = ptr as usize;
    let end = bytes[start..]
        .iter()
        .position(|&b| b == 0)
        .map(|offset| start + offset)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

/// Compile, instantiate and run `main`, returning everything printed.
///
/// The four imports are the whole surface these tests touch: printing either
/// kind of value, comparing two pieces of text, and asking text how long it is.
/// Every one of them is a place where the element type decides which of two
/// correct-looking calls is made.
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
            |mut caller: Caller<'_, HostState>, value: i32| {
                caller.data_mut().output.push_str(&value.to_string());
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_int should register");
    linker
        .func_wrap(
            "env",
            "println_text",
            |mut caller: Caller<'_, HostState>, ptr: i32| {
                let text = c_string(&caller, ptr);
                caller.data_mut().output.push_str(&text);
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_text should register");
    linker
        .func_wrap(
            "env",
            "string_eq",
            |caller: Caller<'_, HostState>, a: i32, b: i32| -> i32 {
                i32::from(c_string(&caller, a) == c_string(&caller, b))
            },
        )
        .expect("string_eq should register");
    linker
        .func_wrap(
            "env",
            "len",
            |caller: Caller<'_, HostState>, ptr: i32| -> i32 {
                let memory = match caller.get_export("memory") {
                    Some(Extern::Memory(memory)) => memory,
                    _ => panic!("module did not export its memory"),
                };
                let bytes = memory.data(&caller);
                let start = ptr as usize;
                let end = bytes[start..]
                    .iter()
                    .position(|&b| b == 0)
                    .map(|offset| start + offset)
                    .unwrap_or(bytes.len());
                (end - start) as i32
            },
        )
        .expect("len should register");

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

/// The error from compiling `source`, or a panic saying it compiled.
fn error_for(source: &str) -> String {
    astrixa::pipeline::compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

// ---------------------------------------------------------------------------
// An array of text
// ---------------------------------------------------------------------------

#[test]
fn an_array_of_text_prints_what_it_holds() {
    // The whole feature in six lines. The assertion is on the *output*, because
    // the failure this prevents is `println_int` receiving a pointer: the module
    // assembles, validates, and prints a number where the program wrote a word.
    let output = run(r#"
        fn main {
            let labels = ["approved", "held"]
            println(labels[0])
            println(labels[1])
        }
        "#);

    assert_eq!(output, "approved\nheld\n");
}

#[test]
fn an_element_of_text_can_be_reassigned() {
    let output = run(r#"
        fn main {
            let labels = ["approved", "held"]
            labels[0] = "review"
            println(labels[0])
            println(labels[1])
        }
        "#);

    assert_eq!(output, "review\nheld\n");
}

#[test]
fn an_element_of_text_is_compared_as_text() {
    // `==` on two pieces of text is `string_eq`, and which comparison lowering
    // emits depends on the element type of the array on one side. Getting that
    // wrong compares a pointer with a length and prints a plausible branch.
    let output = run(r#"
        fn main {
            let labels = ["approved", "held"]
            if labels[0] == "approved" {
                println("first is approved")
            } else {
                println("first is not approved")
            }
            if labels[1] == "approved" {
                println("second is approved")
            } else {
                println("second is not approved")
            }
        }
        "#);

    assert_eq!(output, "first is approved\nsecond is not approved\n");
}

#[test]
fn an_array_of_integers_still_reads_as_integers() {
    // The positive control for the other direction. If an index were typed by
    // the element type in general but this array's element came back as text,
    // `a[0] + 1` would be lowered as a numeric expression over a pointer and
    // `println` would pick the text import.
    let output = run(r#"
        fn main {
            let a = [2, 4, 6]
            println(a[0] + 1)
            println(a[2])
        }
        "#);

    assert_eq!(output, "3\n6\n");
}

#[test]
fn len_of_an_array_counts_elements_whatever_they_are() {
    // `len` on an array reads the length word; it does not care what is in the
    // elements, and it must not start caring.
    let output = run(r#"
        fn main {
            let words = ["a", "bb", "ccc"]
            let numbers = [1, 2, 3, 4]
            println(len(words))
            println(len(numbers))
        }
        "#);

    assert_eq!(output, "3\n4\n");
}

// ---------------------------------------------------------------------------
// Text that arrived from somewhere other than a literal
// ---------------------------------------------------------------------------

#[test]
fn a_returned_string_can_be_stored_in_an_array_and_read_back() {
    // One representation, which is RFC 0009's claim and the reason this file
    // exists at all: a literal and a function's `-> string` return are the same
    // thing now, so an array of one is an array of the other.
    let output = run(r#"
        fn verdict() -> string {
            let padding = 1
            let more = 2
            let still_more = 3
            let and_more = 4
            return "approved"
        }
        fn main {
            let decisions = [verdict(), "held"]
            println(decisions[0])
            if decisions[0] == "approved" {
                println("the array kept it")
            }
        }
        "#);

    assert_eq!(output, "approved\nthe array kept it\n");
}

#[test]
fn a_text_array_crosses_a_function_boundary() {
    // A module's functions are checked with the call sites in the same file, so
    // an unannotated parameter takes the element type the array carries. This is
    // the shape `ROADMAP.md` item 2 was waiting for: text in, text out.
    let output = run(r#"
        fn first(xs) {
            return xs[0]
        }
        fn main {
            let words = ["alpha", "beta"]
            println(first(words))
        }
        "#);

    assert_eq!(output, "alpha\n");
}

#[test]
fn a_text_array_can_hold_a_host_shaped_value_and_a_literal_together() {
    // `ai.classify` returns text from the host; a literal is text from the data
    // section. An array that holds both is the assertion that there is one
    // representation rather than two that usually agree.
    let output = run(r#"
        fn classify() -> string {
            let a = 1
            let b = 2
            let c = 3
            let d = 4
            return "positive"
        }
        fn main {
            let verdicts = [classify(), "negative"]
            println(verdicts[0])
            println(verdicts[1])
        }
        "#);

    assert_eq!(output, "positive\nnegative\n");
}

// ---------------------------------------------------------------------------
// What still refuses, and says why
// ---------------------------------------------------------------------------

#[test]
fn a_literal_that_mixes_types_is_refused_where_it_is_written() {
    let msg = error_for("fn main {\n  let a = [1, \"two\"]\n}\n");
    assert!(
        msg.contains("array elements must all be the same type: expected Int, found String"),
        "unexpected message: {msg}"
    );
}

#[test]
fn text_written_into_an_array_of_integers_is_refused() {
    // The write path is the one that would otherwise store a pointer where an
    // integer is read back from, and it has to be refused at the assignment
    // rather than at the read.
    let msg = error_for("fn main {\n  let a = [1, 2]\n  a[0] = \"two\"\n}\n");
    assert!(
        msg.contains("array elements are Int, given String"),
        "unexpected message: {msg}"
    );
}

#[test]
fn an_array_nothing_has_pinned_cannot_be_indexed() {
    // An empty literal has no elements to read a type from. Refusing beats
    // guessing: `Int` would print a pointer as a number if one were ever stored,
    // and `String` would do the reverse to an integer.
    let msg = error_for("fn main {\n  let a = []\n  println(a[0])\n}\n");
    assert!(
        msg.contains("cannot index this array"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_text_array_where_an_array_of_integers_is_declared_is_refused() {
    // `array` means an array of integers — it always has, because that is all
    // the language could hold when the annotation was written. The element types
    // are both in the message, which is the point of naming them.
    let msg = error_for(
        "fn scale(xs: array, n: int) -> int {\n  let total = 0\n  for i in 0..n {\n    total = total + xs[i]\n  }\n  return total\n}\nfn main {\n  println(scale([\"a\"], 1))\n}\n",
    );
    assert!(
        msg.contains("expects Array of Int, got Array of String"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_parameter_left_unannotated_takes_whatever_the_calls_pass() {
    // The other side of the same rule: with no annotation, the call sites say
    // what arrives, so this accepts an array of text and indexes it correctly.
    let output = run(r#"
        fn describe(xs) {
            println(xs[0])
        }
        fn main {
            describe(["from the caller"])
        }
        "#);

    assert_eq!(output, "from the caller\n");
}
