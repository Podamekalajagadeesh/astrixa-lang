//! Execution oracle.
//!
//! `wat_validity.rs` proves the generated module *validates*. That is not the
//! same as proving it *behaves*: a module can be perfectly valid and still
//! print the wrong thing, or read a string from the wrong offset.
//!
//! These tests instantiate the module in `wasmi`, wire up the same host
//! functions the Node runtime in `runtime/run.js` provides, run `main`, and
//! assert on the captured output. Nothing here depends on `wat2wasm` or any
//! other external tool, so the check is hermetic.

use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

/// Register one host import under `"env"`, failing the test if `wasmi` rejects
/// the signature.
///
/// `func_wrap` returns a `Result` that the previous version of this harness
/// discarded, which meant a mistyped or duplicated registration left the module
/// quietly missing a host function. The symptom then appeared far from the
/// cause: an "unknown import" at instantiation, or - worse - an import that did
/// resolve but pointed at the wrong closure, so a test asserted against output
/// the program never asked for.
macro_rules! wrap {
    ($linker:expr, $name:literal, $f:expr $(,)?) => {
        $linker
            .func_wrap("env", $name, $f)
            .unwrap_or_else(|e| panic!("host import {} was rejected: {e}", $name));
    };
}

/// What the host is pretending to be: the answers the AI builtins give back.
///
/// The Node runtimes return fixed mock text. A test can override these so a
/// program can be shown to *follow* the answer it is given, rather than merely
/// agreeing with whichever answer happens to be hardcoded in the mock.
#[derive(Clone)]
struct HostAnswers {
    generation: String,
    classification: String,
}

impl Default for HostAnswers {
    fn default() -> Self {
        Self {
            generation: "a generated answer".to_string(),
            classification: "positive".to_string(),
        }
    }
}

/// The host's side of the call: captured output plus the answers it gives.
struct HostState {
    output: String,
    answers: HostAnswers,
    /// Where the next host-written string goes.
    ///
    /// A bump cursor rather than a fixed address, matching the Node runtimes. A
    /// single fixed offset means a second builtin call overwrites the first
    /// call's result, so a test holding two host strings at once would compare
    /// one against the other and quietly pass or fail for the wrong reason.
    host_cursor: usize,
}

/// Read a NUL-terminated string the host wrote into the module's memory.
///
/// This is the shape `ai.generate` and the other builtins return: one address,
/// no length, text terminated by a zero byte.
fn decode_c_string(caller: &Caller<'_, HostState>, ptr: i32) -> String {
    let memory = match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };
    let bytes = memory.data(caller);
    let start = (ptr as usize).min(bytes.len());
    let end = bytes[start..]
        .iter()
        .position(|b| *b == 0)
        .map(|offset| start + offset)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

fn print_cstr(mut caller: Caller<'_, HostState>, ptr: i32) {
    let text = decode_c_string(&caller, ptr);
    caller.data_mut().output.push_str(&text);
}

fn println_cstr(mut caller: Caller<'_, HostState>, ptr: i32) {
    let text = decode_c_string(&caller, ptr);
    caller.data_mut().output.push_str(&text);
    caller.data_mut().output.push('\n');
}

/// Where host-written strings start, and the first address handed out.
///
/// A bump cursor starting here matches the Node runtimes. A single fixed offset
/// means a second builtin call overwrites the first call's result, so a test
/// holding two host strings at once would compare one against the other and pass
/// or fail for the wrong reason. The module starts with a single 64KiB page, so
/// the first allocation grows memory, exactly as the runtimes do.
const HOST_STRING_OFFSET: usize = 65536;

/// Write `text` plus a terminator into the module's memory and return its
/// address, the way the AI and Web3 builtins hand strings back.
fn write_host_string(caller: &mut Caller<'_, HostState>, text: &str) -> i32 {
    let memory = match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };

    let payload = text.as_bytes();
    let needed = payload.len() + 1;
    let start = caller.data().host_cursor;

    // Sized before taking the mutable view, since growing reallocates the
    // buffer and any outstanding borrow of it would dangle.
    let available = memory.data(&*caller).len();
    if start + needed > available {
        let shortfall = start + needed - available;
        let pages = shortfall.div_ceil(65536) as u64;
        memory
            .grow(&mut *caller, pages)
            .expect("memory should grow to hold the host string");
    }

    {
        let bytes = memory.data_mut(&mut *caller);
        // Terminator first, so an empty result is still a valid empty string.
        bytes[start] = 0;
        bytes[start + 1..start + 1 + payload.len()].copy_from_slice(payload);
        bytes[start + 1 + payload.len()] = 0;
    }
    caller.data_mut().host_cursor = start + needed;
    (start + 1) as i32
}

/// Run an ASTRIXA program end to end and return everything it printed.
fn run(source: &str) -> String {
    run_with_answers(source, HostAnswers::default())
}

/// As [`run`], but with the host's AI answers under the test's control.
///
/// A mock that always says the same thing cannot show that a program's decision
/// depends on what it was told. Overriding the answer is what turns "this
/// output matches a transcript" into "this output follows the input".
fn run_with_answers(source: &str, answers: HostAnswers) -> String {
    let wat = astrixa::pipeline::compile_to_wat(source, None)
        .unwrap_or_else(|e| panic!("compilation failed: {e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat).unwrap_or_else(|e| {
        panic!("generated WAT failed to encode: {e}\n--- generated wat ---\n{wat}")
    });

    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should compile");

    let mut store = Store::new(
        &engine,
        HostState {
            output: String::new(),
            answers,
            host_cursor: HOST_STRING_OFFSET,
        },
    );
    let mut linker = <Linker<HostState>>::new(&engine);

    // Mirrors the signature codegen emits for `print_str`: (ptr, len).
    wrap!(
        linker,
        "print_str",
        |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
            let memory = match caller.get_export("memory") {
                Some(Extern::Memory(memory)) => memory,
                _ => panic!("module did not export its memory"),
            };
            let bytes = memory.data(&caller);
            let start = (ptr as usize).min(bytes.len());
            let end = start.saturating_add(len as usize).min(bytes.len());
            let text = String::from_utf8_lossy(&bytes[start..end]).into_owned();
            caller.data_mut().output.push_str(&text);
        },
    );

    wrap!(
        linker,
        "println_str",
        |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
            let memory = match caller.get_export("memory") {
                Some(Extern::Memory(memory)) => memory,
                _ => panic!("module did not export its memory"),
            };
            let bytes = memory.data(&caller);
            let start = (ptr as usize).min(bytes.len());
            let end = start.saturating_add(len as usize).min(bytes.len());
            let text = String::from_utf8_lossy(&bytes[start..end]).into_owned();
            caller.data_mut().output.push_str(&text);
            caller.data_mut().output.push('\n');
        },
    );

    // The integer forms take a single value, not a (ptr, len) pair.
    wrap!(
        linker,
        "print_int",
        |mut caller: Caller<'_, HostState>, value: i32| {
            caller.data_mut().output.push_str(&value.to_string());
        }
    );
    wrap!(
        linker,
        "println_int",
        |mut caller: Caller<'_, HostState>, value: i32| {
            caller.data_mut().output.push_str(&value.to_string());
            caller.data_mut().output.push('\n');
        }
    );

    // A string the host produced is passed as a bare pointer to a
    // NUL-terminated buffer, so these read to the terminator.
    wrap!(linker, "print_cstr", print_cstr);
    wrap!(linker, "println_cstr", println_cstr);

    // The AI builtins return a host string. Registering them here lets the
    // tests below drive a program that uses them without depending on the
    // Node runtime.
    wrap!(
        linker,
        "ai_generate",
        |mut caller: Caller<'_, HostState>, _ptr: i32, _len: i32| {
            let text = caller.data().answers.generation.clone();
            write_host_string(&mut caller, &text)
        },
    );
    wrap!(
        linker,
        "ai_classify",
        |mut caller: Caller<'_, HostState>, _ptr: i32, _len: i32| {
            let text = caller.data().answers.classification.clone();
            write_host_string(&mut caller, &text)
        },
    );

    // Two int builtins, so the tests can show that `print` of a builtin call
    // result lowers to the single-value import. The runtime implementations
    // stand in for the real ones.
    wrap!(linker, "abs", |n: i32| n.abs());
    wrap!(linker, "len", |caller: Caller<'_, HostState>,
                          ptr: i32|
     -> i32 {
        let memory = match caller.get_export("memory") {
            Some(Extern::Memory(memory)) => memory,
            _ => panic!("module did not export its memory"),
        };
        let bytes = memory.data(&caller);
        let mut end = (ptr as usize).min(bytes.len());
        while end < bytes.len() && bytes[end] != 0 {
            end += 1;
        }
        (end - ptr as usize) as i32
    },);

    // Text equality, as codegen declares it: two (ptr, len) pairs.
    wrap!(linker, "string_eq", |caller: Caller<'_, HostState>,
                                a_ptr: i32,
                                a_len: i32,
                                b_ptr: i32,
                                b_len: i32|
     -> i32 {
        if a_len != b_len {
            return 0;
        }
        let memory = match caller.get_export("memory") {
            Some(Extern::Memory(memory)) => memory,
            _ => panic!("module did not export its memory"),
        };
        let bytes = memory.data(&caller);
        let read = |ptr: i32, len: i32| -> Option<&[u8]> {
            let start = (ptr.max(0) as usize).min(bytes.len());
            let end = start.saturating_add(len.max(0) as usize);
            bytes.get(start..end.min(bytes.len()))
        };
        match (read(a_ptr, a_len), read(b_ptr, b_len)) {
            (Some(a), Some(b)) => i32::from(a == b),
            _ => 0,
        }
    },);

    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate against the provided imports");

    instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("module should export main")
        .call(&mut store, ())
        .expect("main should run to completion");

    let captured = store.data().output.clone();
    captured
}

#[test]
fn prints_string_literals() {
    let output = run(r#"
        fn main {
            print("hello")
        }
        "#);
    assert_eq!(output, "hello");
}

#[test]
fn calling_a_callable_works_end_to_end() {
    // `score` is stored, passed to `add`, and returned, so this exercises call,
    // arithmetic, locals and the return path rather than a constant-folded no-op.
    let output = run(r#"
        fn add(a, b) {
            return a + b
        }
        fn main {
            let score = add(20, 22)
            if score == 42 {
                println("sum correct")
            } else {
                println("sum wrong")
            }
        }
        "#);
    assert_eq!(output, "sum correct\n");
}

#[test]
fn print_of_a_non_string_is_rejected_with_a_clear_error() {
    // Regression guard: `print` reaches the host as a (ptr, len) pair, so
    // `print(score)` used to emit a module that failed WebAssembly validation
    // with "expected i32 but nothing on stack". Unsupported types must be
    // caught by the type checker instead of miscompiled.
    //
    // The fixture used to be `print(true)`, and that stopped being an error in
    // RFC 0005: a `Bool` is `i32.const 1` and `print_int` takes one, so printing
    // it is now legal and correct. A record is the right thing to test with
    // instead — a record value is an *address*, and printing one would mean
    // printing whatever happened to be mapped at that address, which is the same
    // reason `==` on two records is refused.
    let err = astrixa::pipeline::compile_to_wat(
        r#"
        struct Point { x: int, y: int }
        fn main {
            let p = Point { x: 1, y: 2 }
            print(p)
        }
        "#,
        None,
    )
    .expect_err("print of a record should not compile");

    let message = err.to_string();
    assert!(
        message.contains("'print' expects a string or int argument"),
        "expected a readable diagnostic, got: {message}"
    );
}

#[test]
fn a_boolean_can_be_printed() {
    // Added with RFC 0005, and only worth having because of it: `==` on two
    // booleans was made legal, and with `println` still refusing a `Bool` the
    // answer could be used in a condition and nowhere else.
    //
    // The values are 1 and 0 because that is what a `Bool` is - the compiler
    // emits `i32.const 1` for `true` - so this asserts the representation as well
    // as the fact that it prints.
    let output = run(r#"
        fn main {
            let ready = true
            let done = false
            println(ready)
            println(done)
            println(ready == true)
            println(ready == false)
            println(ready != false)
        }
        "#);

    assert_eq!(
        output,
        "1
0
1
0
1
"
    );
}

#[test]
fn prints_integers() {
    let output = run(r#"
        fn main {
            print(42)
            println(7)
        }
        "#);
    assert_eq!(output, "427\n");
}

#[test]
fn prints_integers_from_variables_and_expressions() {
    // The import is chosen from the argument's inferred type, so these have to
    // resolve to the integer form as well.
    let output = run(r#"
        fn double(n) {
            return n + n
        }
        fn main {
            let score = 90
            println(score)
            println(double(21))
        }
        "#);
    assert_eq!(output, "90\n42\n");
}

#[test]
fn integers_and_strings_use_different_imports_in_one_module() {
    // Both forms in a single function: the per-call decision has to hold when
    // strings and integers are interleaved.
    let output = run(r#"
        fn main {
            print("n=")
            println(1)
            print("s=")
            println("one")
        }
        "#);
    assert_eq!(output, "n=1\ns=one\n");
}

#[test]
fn if_else_selects_the_correct_branch() {
    let output = run(r#"
        fn should_approve(score) {
            if score > 75 {
                return 1
            }
            return 0
        }
        fn main {
            if should_approve(90) == 1 {
                println("Decision: APPROVE")
            } else {
                println("Decision: REJECT")
            }
        }
        "#);
    assert_eq!(output, "Decision: APPROVE\n");
}

#[test]
fn if_else_takes_the_else_branch() {
    let output = run(r#"
        fn should_approve(score) {
            if score > 75 {
                return 1
            }
            return 0
        }
        fn main {
            if should_approve(40) == 1 {
                println("Decision: APPROVE")
            } else {
                println("Decision: REJECT")
            }
        }
        "#);
    assert_eq!(output, "Decision: REJECT\n");
}

#[test]
fn while_loop_runs_to_completion_and_mutates_state() {
    let output = run(r#"
        fn main {
            let i = 0
            while i < 5 {
                i = i + 1
            }
            if i == 5 {
                println("counted to five")
            } else {
                println("wrong count")
            }
        }
        "#);
    assert_eq!(output, "counted to five\n");
}

#[test]
fn nested_loops_terminate() {
    // Guards the `br` depth bookkeeping: the inner loop's back edge is
    // `br 0` and its exit is `br_if 1`, both relative to a `block`+`loop`
    // pair nested inside another `block`+`loop` pair.
    let output = run(r#"
        fn main {
            let i = 0
            let total = 0
            while i < 3 {
                let j = 0
                while j < 2 {
                    j = j + 1
                }
                i = i + 1
            }
            if i == 3 {
                println("outer done")
            } else {
                println("outer stuck")
            }
        }
        "#);
    assert_eq!(output, "outer done\n");
}

#[test]
fn strings_in_separate_functions_decode_correctly() {
    // Regression guard for the string allocator: the data section and each
    // function's constant pointers must agree, or this prints garbage.
    let output = run(r#"
        fn greet {
            print("first")
        }
        fn farewell {
            print("second")
        }
        fn main {
            greet()
            farewell()
        }
        "#);
    assert_eq!(output, "firstsecond");
}

/// The flagship example, read from disk.
fn primary_example() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../examples/ai_transaction_approval.ax"
    ))
    .expect("primary example should be readable")
}

#[test]
fn a_host_string_is_printed_as_text_not_as_an_address() {
    // `ai.generate` returns one pointer to a buffer the host wrote. Typing that
    // as Int made `print(response)` lower to `print_int`, so the program
    // printed the memory address - 2048 - instead of the generated text.
    let output = run(r#"
        fn main {
            let response = ai.generate("Explain ASTRIXA in one sentence")
            print(response)
        }
        "#);
    assert_eq!(output, "a generated answer");
}

#[test]
fn a_host_string_works_with_println_and_in_a_variable() {
    // Same path through `println`, and through a `let` binding, so the decision
    // holds once the value has been stored rather than used inline.
    let output = run(r#"
        fn main {
            let sentiment = ai.classify("This is a positive review!")
            println(sentiment)
        }
        "#);
    assert_eq!(output, "positive\n");
}

#[test]
fn a_host_string_and_a_literal_string_use_different_imports() {
    // Interleaved in one function: a literal is a (ptr, len) pair and a host
    // string is a bare pointer, so the two must not be confused.
    let output = run(r#"
        fn main {
            print("sentiment: ")
            println(ai.classify("great"))
        }
        "#);
    assert_eq!(output, "sentiment: positive\n");
}

#[test]
fn a_host_string_cannot_be_concatenated() {
    // There is no length to concatenate with, so this has to be a diagnostic
    // rather than a module that reads past the end of the buffer.
    let err = astrixa::pipeline::compile_to_wat(
        r#"
        fn main {
            let answer = "prefix: " + ai.generate("hello")
            print(answer)
        }
        "#,
        None,
    )
    .expect_err("concatenating a host string should not compile");

    let message = err.to_string();
    assert!(
        message.contains("no length known at compile time"),
        "expected a readable diagnostic, got: {message}"
    );
}

#[test]
fn primary_example_prints_the_approval_decision() {
    // The workflow the README documents as the project's flagship.
    let output = run(&primary_example());
    assert!(
        output.contains("Workflow: AI-assisted transaction approval"),
        "unexpected output: {output}"
    );
    assert!(
        output.contains("Transaction reason code: 1"),
        "unexpected output: {output}"
    );
    assert!(
        output.contains("Approval score: 90"),
        "unexpected output: {output}"
    );
    assert!(
        output.contains("Decision: APPROVE"),
        "unexpected output: {output}"
    );
    assert!(
        !output.contains("Decision: REJECT"),
        "approved workflow should not print REJECT: {output}"
    );
}

#[test]
fn primary_example_reports_computed_values_not_hardcoded_ones() {
    // The example used to `print("Approval score: 90")` and
    // `print("Transaction reason code: 1")`, printing literals that merely
    // matched what the code happened to compute. Every test that asserted on
    // that output - here and in CI - passed even with the entire computation
    // deleted, because the assertions were comparing literals to literals. The
    // example claims to demonstrate a decision pipeline, so it has to actually
    // run one.
    //
    // Asserting the expected output is not enough on its own: the same literal
    // is also what a hardcoded example would print. So this test re-runs the
    // unmodified example with a different input and requires the output to
    // follow. A hardcoded transcript cannot pass both.
    let original = primary_example();

    let approved = run(&original);
    assert!(
        approved.contains("Transaction reason code: 1"),
        "baseline run should report reason code 1: {approved}"
    );
    assert!(
        approved.contains("Approval score: 90"),
        "baseline run should report score 90: {approved}"
    );

    // Reason code 2 is not the one `analyze_reason` special-cases, so it scores
    // 40 and falls below the approval threshold.
    let rejected_source = original.replace("let reason_code = 1", "let reason_code = 2");
    assert_ne!(
        rejected_source, original,
        "the example should bind `reason_code` in main, so the test can vary it"
    );

    let rejected = run(&rejected_source);
    assert!(
        rejected.contains("Transaction reason code: 2"),
        "reported reason code should follow the input, not a literal: {rejected}"
    );
    assert!(
        rejected.contains("Approval score: 40"),
        "reported score should follow the computation, not a literal: {rejected}"
    );
    assert!(
        rejected.contains("Decision: REJECT"),
        "score 40 is below the threshold, so the decision should flip: {rejected}"
    );
    assert!(
        !rejected.contains("Decision: APPROVE"),
        "the rejected run should not approve: {rejected}"
    );
}

#[test]
fn the_primary_example_decision_follows_the_classifier_verdict() {
    // The example is called "AI-assisted" and its header says the score is only
    // left alone while the classifier says "positive". Until the classifier was
    // on the decision path that was untrue: the program never asked the host
    // anything, so every run of it - whatever a real classifier answered -
    // produced the same transcript.
    //
    // The test runs the file unchanged and varies only the host's answer, so a
    // version that ignored the verdict, or compared the wrong buffer, cannot
    // pass both halves. The reason code is held at 1 the whole time, which is
    // the case that would otherwise approve.
    let source = primary_example();
    assert!(
        source.contains("ai.classify"),
        "the flagship is meant to consult the classifier: {source}"
    );

    let cleared = run_with_answers(
        &source,
        HostAnswers {
            classification: "positive".to_string(),
            ..HostAnswers::default()
        },
    );
    assert!(
        cleared.contains("AI risk assessment: positive"),
        "the run should report the verdict it was given: {cleared}"
    );
    assert!(
        cleared.contains("Approval score: 90"),
        "a cleared verdict should leave the reason-code score alone: {cleared}"
    );
    assert!(
        cleared.contains("Decision: APPROVE"),
        "score 90 is above the threshold, so it should approve: {cleared}"
    );

    let flagged = run_with_answers(
        &source,
        HostAnswers {
            classification: "suspicious".to_string(),
            ..HostAnswers::default()
        },
    );
    assert!(
        flagged.contains("AI risk assessment: suspicious"),
        "the run should report the verdict it was given: {flagged}"
    );
    assert!(
        flagged.contains("Approval score: 60"),
        "a flagged verdict should cost 30 points, not be ignored: {flagged}"
    );
    assert!(
        flagged.contains("Decision: REJECT"),
        "score 60 is below the threshold, so the same reason code should now be \
         rejected: {flagged}"
    );
    assert!(
        !flagged.contains("Decision: APPROVE"),
        "the flagged run should not approve: {flagged}"
    );
}

#[test]
fn printing_an_int_builtin_result_uses_the_int_import() {
    // `abs` is declared as returning an int. Lowering did not consult the stdlib
    // registry, so the type of `abs(x)` was unknown and `print` fell back to the
    // two-value string import. The module then failed to encode with a bare
    // "type mismatch in call, expected [i32, i32] but got [i32]" - a much worse
    // way to learn that a number was being printed.
    let output = run(r#"
        fn main {
            println(abs(0 - 42))
        }
        "#);
    assert_eq!(output, "42\n");
}

#[test]
fn printing_a_len_result_uses_the_int_import() {
    // Same decision, one layer deeper: `len` of a host string returns a number,
    // so `println` of it must also pick the single-value import.
    let output = run(r#"
        fn main {
            let generated = ai.generate("a prompt")
            println(len(generated))
        }
        "#);
    assert_eq!(
        output, "18\n",
        "\"a generated answer\" is 18 bytes, so `len` should report 18"
    );
}

#[test]
fn string_concatenation_is_rejected() {
    // A literal string reaches the host as a (ptr, len) pair while a local holds
    // one slot, so the pair does not survive being stored and no concatenation
    // is emitted. This used to compile: `println("hello" + "world")` printed
    // `world` followed by uninitialised memory. Silently wrong output is worse
    // than a refused program.
    let err = astrixa::pipeline::compile_to_wat(
        r#"
        fn main {
            println("hello" + "world")
        }
        "#,
        None,
    )
    .expect_err("string concatenation should not compile");

    let message = err.to_string();
    assert!(
        message.contains("string concatenation is not implemented"),
        "expected a readable diagnostic, got: {message}"
    );
}

#[test]
fn len_of_a_string_literal_is_rejected() {
    // `len` takes a single pointer and reads to the NUL terminator, but a
    // literal arrives as a (ptr, len) pair with no terminator. This used to
    // compile to a module that printed an empty line where the length belonged.
    let err = astrixa::pipeline::compile_to_wat(
        r#"
        fn main {
            println(len("hello"))
        }
        "#,
        None,
    )
    .expect_err("len of a string literal should not compile");

    let message = err.to_string();
    assert!(
        message.contains("does not accept a string literal"),
        "expected a readable diagnostic, got: {message}"
    );
}

#[test]
fn a_rejected_comparison_names_the_operator_that_was_written() {
    // The `==` and `!=` arms used to be one combined arm, so the diagnostic
    // could only see the two operands. An operand is never itself a comparison,
    // which meant every message said `==` - someone writing `!=` was told they
    // had written `==`, pointing them at the wrong line.
    for (source, expected) in [
        (r#"fn main { if 1 == "a" { println(1) } }"#, "'==' requires"),
        (r#"fn main { if 1 != "a" { println(1) } }"#, "'!=' requires"),
    ] {
        let err = astrixa::pipeline::compile_to_wat(source, None)
            .expect_err("comparing a number to text should not compile");
        let message = err.to_string();
        assert!(
            message.contains(expected),
            "expected {expected:?} in the diagnostic, got: {message}"
        );
    }
}

#[test]
fn len_of_a_host_string_is_allowed() {
    // The counterpart to the rejection above: a host string is a single
    // NUL-terminated pointer, so `len` is meaningful there and must keep
    // working.
    let output = run(r#"
        fn main {
            println(len(ai.classify("a positive review")))
        }
        "#);
    assert_eq!(output, "8\n", "\"positive\" is 8 bytes");
}

#[test]
fn two_literals_can_be_compared() {
    let output = run(r#"
        fn main {
            if "approve" == "approve" {
                println("same")
            } else {
                println("different")
            }
        }
        "#);
    assert_eq!(output, "same\n");
}

#[test]
fn two_different_literals_are_not_equal() {
    let output = run(r#"
        fn main {
            if "approve" == "reject" {
                println("same")
            } else {
                println("different")
            }
        }
        "#);
    assert_eq!(output, "different\n");
}

#[test]
fn equal_length_literals_with_different_bytes_are_not_equal() {
    // "positive" and "negative" are both 8 bytes, so a comparison that only
    // checked the lengths - or that compared nothing at all - would call them
    // equal and print "same". Every other test here compares strings of
    // different lengths, so none of them would notice that.
    let output = run(r#"
        fn main {
            if "positive" == "negative" {
                println("same")
            } else {
                println("different")
            }
        }
        "#);
    assert_eq!(output, "different\n");
}

#[test]
fn a_host_string_of_equal_length_but_different_bytes_is_not_a_literal_match() {
    // The same distinction on the path that has to materialise a length: the
    // answer below is exactly as long as the literal it is compared against.
    let answers = HostAnswers {
        classification: "negative".to_string(),
        ..HostAnswers::default()
    };
    let output = run_with_answers(
        r#"
        fn main {
            let risk = ai.classify("a transaction description")
            if risk == "positive" {
                println("low risk")
            } else {
                println("needs review")
            }
        }
        "#,
        answers,
    );
    assert_eq!(output, "needs review\n");
}

#[test]
fn not_equal_is_the_negation_of_equal() {
    // `string_eq` reports 1 for equal, so `!=` is built on `i32.eqz` over that
    // flag. If the negation were dropped, this would take the wrong branch.
    let output = run(r#"
        fn main {
            if "approve" != "reject" {
                println("different")
            } else {
                println("same")
            }
        }
        "#);
    assert_eq!(output, "different\n");
}

#[test]
fn a_host_string_can_be_compared_against_a_literal() {
    // The case that has no way to work without materialising the length: the
    // host string is one bare pointer, the literal is a (ptr, len) pair, so the
    // compiler has to ask the host how long the string is before it can compare.
    let output = run(r#"
        fn main {
            let risk = ai.classify("a transaction description")
            if risk == "positive" {
                println("low risk")
            } else {
                println("needs review")
            }
        }
        "#);
    assert_eq!(output, "low risk\n");
}

#[test]
fn a_local_is_printed_as_the_type_it_has_in_its_own_function() {
    // The same name, bound to two different types in two different functions.
    //
    // `print` picks between a one-value integer import and a two-value text one
    // from the type of its argument, and that type has to be looked up in the
    // scope of the function doing the printing. The type checker used to leave
    // every function's locals in one shared table when it finished, so this
    // program passed by accident: whichever function was lowered last decided
    // what the other one did. Stopping that leak was correct and broke this,
    // because the type of `value` was then unavailable by the time lowering ran
    // — so the module that resulted failed WebAssembly validation.
    //
    // `report` is lowered after `check_number`, so a shared table would classify
    // `value` as an integer and emit `println_int` for a host string. The build
    // fails outright, which is the honest outcome rather than a wrong transcript.
    let wat = astrixa::pipeline::compile_to_wat(
        r#"
        fn check_number() {
            let value = 7
            println(value)
        }
        fn report() {
            let value = ai.classify("a transaction description")
            println(value)
        }
        fn main {
            check_number()
            report()
        }
        "#,
        None,
    )
    .expect("both locals are declared in their own function");

    let wasm = wat::parse_str(&wat).expect("generated WAT should parse");
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .expect("a local must be printed as its own type, in either function");
}

#[test]
fn a_host_string_comparison_follows_the_answer_the_host_gives() {
    // The mock always says "positive", so asserting that one transcript matches
    // proves nothing about whether the comparison is real. Changing only the
    // host's answer has to change the branch: an implementation that ignored the
    // result, or compared the wrong buffer, could not pass both halves.
    let program = r#"
        fn main {
            let risk = ai.classify("a transaction description")
            if risk == "positive" {
                println("low risk")
            } else {
                println("needs review")
            }
        }
        "#;

    let matching = HostAnswers {
        classification: "positive".to_string(),
        ..HostAnswers::default()
    };
    assert_eq!(run_with_answers(program, matching), "low risk\n");

    let differing = HostAnswers {
        classification: "suspicious".to_string(),
        ..HostAnswers::default()
    };
    assert_eq!(run_with_answers(program, differing), "needs review\n");
}

#[test]
fn two_host_strings_can_be_compared() {
    // Two separately allocated host strings, not a host string against a
    // literal. The harness hands out each answer from its own region, so this
    // fails if either read came from the other's buffer.
    let answers = HostAnswers {
        generation: "a generated answer".to_string(),
        classification: "a generated answer".to_string(),
    };
    let output = run_with_answers(
        r#"
        fn main {
            let generated = ai.generate("a prompt")
            let classified = ai.classify("a prompt")
            if generated == classified {
                println("identical")
            } else {
                println("different")
            }
        }
        "#,
        answers.clone(),
    );
    assert_eq!(output, "identical\n");

    // And with the second answer changed, the same program must disagree.
    let answers = HostAnswers {
        generation: "a generated answer".to_string(),
        classification: "positive".to_string(),
    };
    let output = run_with_answers(
        r#"
        fn main {
            let generated = ai.generate("a prompt")
            let classified = ai.classify("a prompt")
            if generated == classified {
                println("identical")
            } else {
                println("different")
            }
        }
        "#,
        answers,
    );
    assert_eq!(output, "different\n");
}

#[test]
fn a_prefix_of_a_longer_string_is_not_equal_to_it() {
    // "positive" is a prefix of the response for a "positive" prompt. A
    // comparison that stopped at the shorter length, or that ignored the length
    // entirely, would call these equal.
    let answers = HostAnswers {
        classification: "positive but quite long".to_string(),
        ..HostAnswers::default()
    };
    let output = run_with_answers(
        r#"
        fn main {
            let risk = ai.classify("a transaction description")
            if risk == "positive" {
                println("low risk")
            } else {
                println("needs review")
            }
        }
        "#,
        answers,
    );
    assert_eq!(output, "needs review\n");
}

// ---------------------------------------------------------------- logical ops

#[test]
fn and_or_not_follow_the_truth_table() {
    // Every combination, so an operator that happened to always be true or
    // always false could not pass.
    let output = run(r#"
        fn main {
            if true && true { println(1) }
            if true && false { println(2) }
            if false && true { println(3) }
            if false && false { println(4) }
            if true || false { println(5) }
            if true || true { println(6) }
            if false || true { println(7) }
            if false || false { println(8) }
            if !true { println(9) }
            if !false { println(10) }
        }
        "#);

    assert_eq!(output, "1\n5\n6\n7\n10\n");
}

#[test]
fn and_does_not_evaluate_its_right_hand_side_when_the_left_is_false() {
    // The point of a logical operator. `100 / 0` traps, so this only passes if
    // the division is skipped - an `i32.and` would evaluate it and the program
    // would die at runtime.
    let output = run(r#"
        fn guarded(n) {
            if n != 0 && 100 / n > 1 {
                return 1
            }
            return 0
        }
        fn main {
            println(guarded(0))
            println(guarded(4))
        }
        "#);

    assert_eq!(output, "0\n1\n");
}

#[test]
fn or_does_not_evaluate_its_right_hand_side_when_the_left_is_true() {
    // The same guarantee for `||`, which is lowered through De Morgan. A call
    // that prints would be visible, so a transcript test catches it.
    let output = run(r#"
        fn would_print() {
            println(99)
            return 1
        }
        fn main {
            if true || would_print() == 1 {
                println(7)
            }
            if false || would_print() == 1 {
                println(8)
            }
        }
        "#);

    // One 99, from the `false ||` side only.
    assert_eq!(output, "7\n99\n8\n");
}

#[test]
fn logical_operators_associate_the_usual_way() {
    // `||` is looser than `&&`, and `!` binds tighter than both, so
    // `!a && b` is `(!a) && b`.
    let output = run(r#"
        fn main {
            if !false && true { println(1) }
            if !(false && false) { println(2) }
            if true || false && false { println(3) }
            if (true || false) && false { println(4) }
        }
        "#);

    assert_eq!(output, "1\n2\n3\n");
}

#[test]
fn a_logical_operator_rejects_a_non_condition() {
    // Text has no truth value here, so `&&` on a string is a type error rather
    // than a runtime surprise.
    let err =
        astrixa::pipeline::compile_to_wat(r#"fn main { if "yes" && true { println(1) } }"#, None)
            .expect_err("a string is not a condition");

    let message = err.to_string();
    assert!(
        message.contains("&&") && message.contains("String"),
        "the error should name the operator and the type, got: {message}"
    );
}

#[test]
fn bang_rejects_a_non_condition() {
    let err = astrixa::pipeline::compile_to_wat(r#"fn main { if !"yes" { println(1) } }"#, None)
        .expect_err("a string is not a condition");

    let message = err.to_string();
    assert!(
        message.contains("'!'") && message.contains("String"),
        "the error should name the operator and the type, got: {message}"
    );
}

// ----------------------------------------------------------------- for loops

#[test]
fn a_for_loop_counts_from_its_start_up_to_but_not_including_its_end() {
    let output = run(r#"
        fn main {
            for i in 0..4 {
                println(i)
            }
        }
        "#);

    assert_eq!(output, "0\n1\n2\n3\n");
}

#[test]
fn an_empty_range_runs_no_iterations() {
    // Half-open, so `3..3` is empty. A loop that ran once here would also
    // suggest the bounds were compared the wrong way round.
    let output = run(r#"
        fn main {
            for i in 3..3 {
                println(i)
            }
            for j in 4..2 {
                println(j)
            }
            println("after")
        }
        "#);

    assert_eq!(output, "after\n");
}

#[test]
fn a_for_loop_accumulates() {
    let output = run(r#"
        fn main {
            let total = 0
            for i in 1..5 {
                total = total + i
            }
            println(total)
        }
        "#);

    assert_eq!(output, "10\n");
}

#[test]
fn a_for_loop_can_nest_and_its_variable_is_per_loop() {
    // Two loops with the same variable name must not interfere, which is what
    // the desugaring's `let` has to get right.
    let output = run(r#"
        fn main {
            for i in 0..2 {
                println(i)
            }
            for i in 5..7 {
                println(i)
            }
        }
        "#);

    assert_eq!(output, "0\n1\n5\n6\n");
}

#[test]
fn a_for_loop_over_a_computed_range_works() {
    // The bounds are expressions, not literals.
    let output = run(r#"
        fn double(n) { return n * 2 }
        fn main {
            for i in 0..double(3) {
                println(i)
            }
        }
        "#);

    assert_eq!(output, "0\n1\n2\n3\n4\n5\n");
}

#[test]
fn a_for_loop_may_return_from_inside_its_body() {
    // The increment comes after the body, so a `return` leaves immediately
    // rather than running the increment on the way out.
    let output = run(r#"
        fn first_over(n) {
            for i in 0..100 {
                if i > n {
                    return i
                }
            }
            return 0 - 1
        }
        fn main {
            println(first_over(3))
        }
        "#);

    assert_eq!(output, "4\n");
}

#[test]
fn a_for_loop_needs_a_range() {
    let err = astrixa::pipeline::compile_to_wat("fn main { for i in 10 { println(i) } }", None)
        .expect_err("a single bound is not a range");

    let message = err.to_string();
    assert!(
        message.contains(".."),
        "the error should mention the range operator, got: {message}"
    );
}

// --------------------------------------------------------- break and continue

#[test]
fn break_leaves_a_while_loop() {
    let output = run(r#"
        fn main {
            let i = 0
            while true {
                i = i + 1
                if i == 3 {
                    break
                }
            }
            println(i)
        }
        "#);

    assert_eq!(output, "3\n");
}

#[test]
fn continue_skips_the_rest_of_a_while_body() {
    let output = run(r#"
        fn main {
            let i = 0
            while i < 4 {
                i = i + 1
                if i == 2 {
                    continue
                }
                println(i)
            }
        }
        "#);

    assert_eq!(output, "1\n3\n4\n");
}

#[test]
fn break_in_a_for_loop_stops_it() {
    let output = run(r#"
        fn main {
            for i in 0..10 {
                if i == 3 {
                    break
                }
                println(i)
            }
            println("done")
        }
        "#);

    assert_eq!(output, "0\n1\n2\ndone\n");
}

#[test]
fn continue_in_a_for_loop_still_advances_the_variable() {
    // The part that is easy to get wrong. `continue` branches back to the top
    // of the loop, so with the increment at the bottom of the body it would be
    // skipped every time and the loop would never end. The desugaring puts the
    // increment before the test for exactly this reason.
    let output = run(r#"
        fn main {
            for i in 0..5 {
                if i == 0 {
                    continue
                }
                println(i)
            }
            println("done")
        }
        "#);

    assert_eq!(output, "1\n2\n3\n4\ndone\n");
}

#[test]
fn break_leaves_only_the_innermost_of_two_nested_loops() {
    // A `br` to a hard-coded depth would leave the wrong one. The target is
    // resolved against the depth recorded when each loop was entered.
    let output = run(r#"
        fn main {
            for i in 0..3 {
                for j in 0..3 {
                    if j == 1 {
                        break
                    }
                    println(i * 10 + j)
                }
            }
            println("done")
        }
        "#);

    assert_eq!(output, "0\n10\n20\ndone\n");
}

#[test]
fn continue_in_an_inner_loop_does_not_skip_the_outer_one() {
    let output = run(r#"
        fn main {
            for i in 0..2 {
                for j in 0..3 {
                    if j == 1 {
                        continue
                    }
                    println(i * 10 + j)
                }
            }
        }
        "#);

    assert_eq!(output, "0\n2\n10\n12\n");
}

#[test]
fn a_break_outside_a_loop_is_rejected() {
    // Left to codegen it would be a branch with no label to point at.
    let err = astrixa::pipeline::compile_to_wat("fn main { break }", None)
        .expect_err("break outside a loop");

    let message = err.to_string();
    assert!(
        message.contains("break") && message.contains("inside a loop"),
        "the error should say what is wrong, got: {message}"
    );
}

#[test]
fn a_break_in_a_function_does_not_borrow_the_callers_loop() {
    // A `break` leaves the function it is written in. The function is not a
    // loop, so this is an error rather than a jump out of the caller's `for`.
    let err = astrixa::pipeline::compile_to_wat(
        r#"
        fn helper() {
            break
        }
        fn main {
            for i in 0..3 {
                helper()
            }
        }
        "#,
        None,
    )
    .expect_err("a function body is not a loop");

    assert!(err.to_string().contains("inside a loop"), "got: {err}");
}

// -------------------------------------------------------------------- arrays

#[test]
fn an_array_literal_can_be_read() {
    let output = run(r#"
        fn main {
            let a = [10, 20, 30]
            println(a[0])
            println(a[2])
        }
        "#);

    assert_eq!(output, "10\n30\n");
}

#[test]
fn an_element_can_be_assigned() {
    let output = run(r#"
        fn main {
            let a = [1, 2, 3]
            a[1] = 99
            println(a[0])
            println(a[1])
            println(a[2])
        }
        "#);

    // Only the assigned element moves; the neighbours are what would be clobbered
    // if the element address were computed wrong.
    assert_eq!(output, "1\n99\n3\n");
}

#[test]
fn an_index_can_be_any_integer_expression() {
    let output = run(r#"
        fn main {
            let a = [5, 6, 7, 8]
            let i = 3
            println(a[i - 1])
            println(a[1 + 1])
            println(a[i * 2 - 4])
        }
        "#);

    // a[2], a[2] again, and a[2] a third time - written three different ways.
    assert_eq!(output, "7\n7\n7\n");
}

#[test]
fn an_array_can_be_filled_and_read_back_in_loops() {
    // The reason arrays exist: build a table, then walk it. `xs[i] = i * i`
    // stores through the allocator's memory, so a wrong element stride or a wrong
    // base would show up here rather than in a literal read.
    let output = run(r#"
        fn main {
            let xs = [0, 0, 0, 0, 0]
            for i in 0..5 {
                xs[i] = i * i
            }
            for i in 0..5 {
                println(xs[i])
            }
        }
        "#);

    assert_eq!(output, "0\n1\n4\n9\n16\n");
}

#[test]
fn an_empty_array_allocates_without_disturbing_its_neighbours() {
    // Deliberately not reading `a[0]`. There are no bounds checks, so that read
    // would be out of bounds and its value would be whatever happens to be in
    // memory - a test that depended on it would be asserting on a coincidence.
    let output = run(r#"
        fn main {
            let before = [1, 2, 3]
            let a = []
            let after = [7, 8, 9]
            println(before[0])
            println(after[0])
        }
        "#);

    assert_eq!(output, "1\n7\n");
}

#[test]
fn separate_arrays_do_not_share_storage() {
    // Two allocations in a row: if the heap pointer failed to advance, the second
    // literal would overwrite the first.
    let output = run(r#"
        fn main {
            let a = [1, 2, 3]
            let b = [7, 8, 9]
            println(a[0])
            println(b[0])
            a[0] = 111
            println(b[0])
        }
        "#);

    assert_eq!(output, "1\n7\n7\n");
}

#[test]
fn an_array_can_be_passed_to_a_function() {
    // The address has to survive a call. Parameters have no annotation, so their
    // type is inferred from the call - and that inference has to happen before
    // the body is checked, or `xs[i]` inside the body sees an `Int` parameter.
    let output = run(r#"
        fn total(xs, n) {
            let t = 0
            for i in 0..n {
                t = t + xs[i]
            }
            return t
        }
        fn main {
            let a = [1, 2, 3, 4]
            println(total(a, 4))
            let b = [10, 20]
            println(total(b, 2))
        }
        "#);

    assert_eq!(output, "10\n30\n");
}

#[test]
fn len_of_an_array_is_its_element_count() {
    // `len` is one host import and two meanings. The runtime's is a
    // NUL-terminated cstring reader, which is right for a host string and wrong
    // for an array: an array is a length word followed by the elements, so
    // scanning that memory for a zero byte reads the high bytes of the length.
    //
    // The old answer is arithmetic rather than subtle. The header of `[1, 2, 3]`
    // is `03 00 00 00`, so byte 1 is a zero and the scan stops one byte in —
    // `len` returned 1. Every array length was wrong by an amount that depended
    // on the length itself, and a loop bounded by one ran once.
    //
    // `ArrayLen` was written alongside the array instructions and never emitted.
    // The compiler knows which of the two it is holding, so it now reads the
    // length word: one `i32.load offset=0`, no host import, no runtime change.
    //
    // 0, 1, 255 and 256 are all here because the wrong answer was a function of
    // the length. A single length would pass against a fix that was merely
    // different.
    // Written out rather than spelled as one giant literal, so a length is
    // counted by the code rather than by whoever typed the line. The sizes are
    // the interesting ones: 0 and 1 are the cstring answer as well as the array
    // answer, and 255 and 256 are where the length's high byte first becomes
    // non-zero — which is exactly the byte the old scan was stopping on.
    let mut source = String::from("fn main {\n    println(len([]))\n");
    let mut expected = String::from("0\n");
    for size in [1usize, 2, 3, 255, 256, 300] {
        let elements = vec!["0"; size].join(", ");
        source.push_str(&format!("    let a{size} = [{elements}]\n"));
        source.push_str(&format!("    println(len(a{size}))\n"));
        expected.push_str(&format!("{size}\n"));
    }
    source.push_str("}\n");

    let output = run(&source);

    assert_eq!(output, expected);
}

#[test]
fn a_loop_bounded_by_len_runs_the_whole_array() {
    // The case the `len` bug turned into a silent one: a loop bounded by a length
    // that was always 1 iterated once, so a "mean" or a "sum" was the first
    // element and the program looked like it had worked.
    let output = run(r#"
        fn mean(xs) {
            let n = len(xs)
            let i = 0
            let total = 0
            while i < n {
                total = total + xs[i]
                i = i + 1
            }
            if n == 0 {
                return 0
            }
            return total / n
        }
        fn main {
            println(mean([1, 2, 3, 4, 5]))
            println(mean([10, 20, 30, 40]))
        }
        "#);

    // 3 and 25, not 1 and 10.
    assert_eq!(output, "3\n25\n");
}

#[test]
fn len_of_a_host_string_is_still_a_cstring_length() {
    // The other half of the split, and the reason the fix could not be "make
    // `len` read a header": a host string is one NUL-terminated pointer with no
    // header, so the two readings are genuinely different and the compiler has to
    // choose between them.
    //
    // The answer is set through the harness rather than left to the mock, so the
    // expected length is a number the test chose. A header read at the string's
    // address would return whatever the first four bytes happened to spell, which
    // for "12345" is 875770417 — a number large enough that the two readings
    // cannot be confused.
    let output = run_with_answers(
        r#"
        fn main {
            let generated = ai.generate("prompt")
            println(len(generated))
        }
        "#,
        HostAnswers {
            generation: "12345".to_string(),
            classification: "positive".to_string(),
        },
    );

    assert_eq!(output, "5\n", "a five-byte host string is five bytes long");
}

#[test]
fn many_allocations_grow_memory_without_clobbering_anything() {
    // 12000 arrays of 3 elements is 192KB, past the initial 64KB page, so the
    // allocator has to call `memory.grow`. `keep[0]` was written first and read
    // last, so a heap that restarted or overran would corrupt it.
    let output = run(r#"
        fn main {
            let keep = [0]
            for i in 0..12000 {
                let v = [i, i + 1, i + 2]
                keep[0] = v[0]
            }
            println(keep[0])
        }
        "#);

    assert_eq!(output, "11999\n");
}

#[test]
fn the_heap_starts_after_the_string_literals() {
    // The heap begins where the data section ends. If it began at 0 it would
    // write over every string in the program.
    let output = run(r#"
        fn main {
            println("first")
            let a = [1, 2, 3]
            println(a[1])
            println("last")
        }
        "#);

    assert_eq!(output, "first\n2\nlast\n");
}

#[test]
fn indexing_a_non_array_is_rejected() {
    let err = astrixa::pipeline::compile_to_wat("fn main { let x = 1\nx[0] }", None)
        .expect_err("an integer has nothing to index");

    assert!(err.to_string().contains("cannot index"), "got: {err}");
}

#[test]
fn indexing_with_a_non_integer_is_rejected() {
    let err = astrixa::pipeline::compile_to_wat("fn main { let a = [1]\na[\"x\"] }", None)
        .expect_err("a string is not an index");

    assert!(
        err.to_string().contains("index must be an integer"),
        "got: {err}"
    );
}

#[test]
fn an_array_of_non_integers_is_rejected() {
    // A string is a (ptr, len) pair and a slot holds one value, so there is no
    // representation for text in an array yet. Saying so is better than silently
    // storing half a string.
    let err = astrixa::pipeline::compile_to_wat("fn main { let a = [1, \"two\"] }", None)
        .expect_err("array elements are integers");

    assert!(
        err.to_string().contains("array elements must be integers"),
        "got: {err}"
    );
}

#[test]
fn a_nested_array_literal_is_rejected() {
    let err = astrixa::pipeline::compile_to_wat("fn main { let a = [[1]] }", None)
        .expect_err("arrays of arrays are not implemented");

    assert!(
        err.to_string().contains("array elements must be integers"),
        "got: {err}"
    );
}

// --------------------------------------------------------- type annotations

#[test]
fn a_parameter_can_declare_its_type() {
    // The point of an annotation: the parameter's type no longer depends on
    // where it is called from. Here it is called once, with an array.
    let output = run(r#"
        fn total(xs: Array, n: Int) {
            let t = 0
            for i in 0..n {
                t = t + xs[i]
            }
            return t
        }
        fn main {
            let a = [1, 2, 3, 4]
            println(total(a, 4))
        }
        "#);

    assert_eq!(output, "10\n");
}

#[test]
fn a_local_can_declare_its_type() {
    let output = run(r#"
        fn main {
            let t: Int = 0
            let xs: Array = [5, 6]
            println(t + xs[1])
        }
        "#);

    assert_eq!(output, "6\n");
}

#[test]
fn an_annotated_parameter_is_checked_at_every_call() {
    // Without the annotation, inference from a first call with an array would
    // have widened this parameter to Array and let the second call through.
    // With it, the second call is a type error.
    let err = astrixa::pipeline::compile_to_wat(
        r#"
        fn takes_int(x: Int) {
            return x
        }
        fn main {
            let a = [1]
            takes_int(a)
        }
        "#,
        None,
    )
    .expect_err("an array is not an Int");

    assert!(
        err.to_string().contains("expects Int, got Array"),
        "got: {err}"
    );
}

#[test]
fn a_declared_local_is_checked_against_its_value() {
    let err = astrixa::pipeline::compile_to_wat("fn main { let x: Int = \"hello\" }", None)
        .expect_err("a string is not an Int");

    let message = err.to_string();
    assert!(
        message.contains("declared Int") && message.contains("given String"),
        "the message should name both types, got: {message}"
    );
}

#[test]
fn an_unknown_type_name_is_rejected_with_the_known_ones() {
    let err = astrixa::pipeline::compile_to_wat("fn main { let x: Bogus = 1 }", None)
        .expect_err("there is no Bogus type");

    let message = err.to_string();
    assert!(
        message.contains("unknown type 'Bogus'")
            && message.contains("expected one of int, float, bool, string, array"),
        "the message should list what is available, got: {message}"
    );
}

#[test]
fn a_type_naming_a_non_value_is_rejected() {
    // `Void` is what a function with no meaningful return gets. There is no
    // value to be one, so `Void` is not a type a declaration may name.
    let err = astrixa::pipeline::compile_to_wat("fn main { let x: Void = 1 }", None)
        .expect_err("Void is not a value type");

    assert!(
        err.to_string().contains("unknown type 'Void'"),
        "got: {err}"
    );
}

#[test]
fn an_unannotated_parameter_still_infers_from_its_calls() {
    // Annotations are optional, so the older unannotated form has to keep
    // working - including for an array, which is the case inference had to be
    // widened to accept.
    let output = run(r#"
        fn total(xs, n) {
            let t = 0
            for i in 0..n {
                t = t + xs[i]
            }
            return t
        }
        fn main {
            println(total([1, 2, 3], 3))
        }
        "#);

    assert_eq!(output, "6\n");
}

#[test]
fn a_type_name_does_not_depend_on_its_capitalisation() {
    // The examples in this repository write `int` and `string`. Accepting only
    // one spelling would make a type name the only place a capital letter
    // matters, which reads as a trap rather than a convention.
    let output = run(r#"
        fn scaled(xs: array, n: int) {
            let total: int = 0
            for i in 0..n {
                total = total + xs[i]
            }
            return total
        }
        fn main {
            println(scaled([2, 3], 2))
        }
        "#);

    assert_eq!(output, "5\n");
}

// -------------------------------------------------- statement terminators

#[test]
fn a_semicolon_may_terminate_a_statement() {
    // The language reads a statement list by looking for the next keyword or
    // `}`, so the terminator is optional. Accepting it is what lets the examples
    // in this repository, which terminate their statements, parse at all.
    let output = run(r#"
        fn main {
            let total = 0;
            for i in 0..3 {
                total = total + i;
            };
            if total > 2 {
                println(total);
            };
        }
        "#);

    assert_eq!(output, "3\n");
}

#[test]
fn a_semicolon_may_terminate_a_top_level_declaration() {
    let output = run(r#"
        fn twice(n: Int) {
            return n + n;
        };
        fn main {
            println(twice(21));
        };
        "#);

    assert_eq!(output, "42\n");
}

#[test]
fn terminators_are_optional_and_interchangeable() {
    // The same program written both ways has to produce the same thing, or the
    // terminator is a feature rather than a spelling.
    let with = run(r#"
        fn main {
            let a = [1, 2, 3];
            a[1] = 9;
            println(a[1]);
        }
        "#);
    let without = run(r#"
        fn main {
            let a = [1, 2, 3]
            a[1] = 9
            println(a[1])
        }
        "#);

    assert_eq!(with, "9\n");
    assert_eq!(with, without);
}

#[test]
fn a_repeated_terminator_is_not_a_statement() {
    // `;;` and a `;` before the closing brace both have to be harmless rather
    // than producing a statement with nothing in it.
    let output = run(r#"
        fn main {
            let n = 1;;
            println(n);
            ;;
        }
        "#);

    assert_eq!(output, "1\n");
}

// -------------------------------------------------- malformed programs

#[test]
fn a_function_body_has_to_be_closed() {
    // `parse_block` stops at end of input as well as at `}`, so a body that is
    // never closed used to return whatever it had read and the rest of the file
    // was swallowed by the top-level catch-all. The result was a valid, almost
    // empty module that ran and printed nothing - a syntax error that compiled
    // to a success.
    let err = astrixa::pipeline::compile_to_wat("fn main {\n  let n = 1\n  println(n)\n", None)
        .expect_err("a function body has to be closed");

    assert!(
        err.to_string()
            .contains("Expected '}' to close the function body"),
        "got: {err}"
    );
}

#[test]
fn a_while_body_has_to_be_closed() {
    // The same class of mistake, for the construct that already checked.
    let err =
        astrixa::pipeline::compile_to_wat("fn main {\n  while true {\n    println(1)\n}\n", None)
            .expect_err("a while body has to be closed");

    assert!(!err.to_string().is_empty(), "expected a syntax error");
}

#[test]
fn a_program_whose_later_statements_are_unreachable_is_still_parsed() {
    // The `}` being required means a function ends where it says it does, so
    // what follows is top level rather than part of the body.
    let output = run(r#"
        fn first() {
            println("first")
        }
        fn second() {
            println("second")
        }
        fn main {
            first()
            second()
        }
        "#);

    assert_eq!(output, "first\nsecond\n");
}
