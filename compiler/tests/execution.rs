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

/// How the host places the strings it writes into module memory.
///
/// The shared path is the fix for the H1 overlap: the host asks the module's
/// own exported `__alloc` for every block, so host strings and module arrays
/// share one bump cursor and can never land on top of each other. The legacy
/// path is the pre-fix behaviour - a cursor starting at the end of linear
/// memory - kept only so a test can prove that placement is what corrupted
/// host strings, by running the same program both ways.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HostAlloc {
    Shared,
    LegacyEndOfMemory,
}

/// The host's side of the call: captured output plus the answers it gives.
struct HostState {
    output: String,
    answers: HostAnswers,
    /// Where host-written strings go - see [`HostAlloc`].
    alloc: HostAlloc,
    /// Where the next host-written string goes under
    /// [`HostAlloc::LegacyEndOfMemory`]. Unused by the shared path, which has
    /// no cursor of its own: the module's `$heap` global is the only one.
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

/// Write `text` plus a terminator into the module's memory and return its
/// address, the way the AI and Web3 builtins hand strings back.
///
/// The block comes from the module's own exported `__alloc` - the same bump
/// allocator arrays, records and host strings all share. The host used to keep
/// a second cursor starting at the end of linear memory while the module's
/// allocator started after the static data and grew upward through the same
/// memory: enough module allocations walked the heap into the host's region and
/// overwrote live host strings, which then printed as empty or garbage text.
/// There is one cursor now, in the module, and this function merely asks it
/// for a block the way any allocation happens.
fn write_host_string(caller: &mut Caller<'_, HostState>, text: &str) -> i32 {
    let payload = text.as_bytes();
    let needed = payload.len() + 1;
    assert!(
        needed <= i32::MAX as usize,
        "the test's host strings are small; {needed} bytes is not"
    );

    let start = match caller.data().alloc {
        HostAlloc::Shared => {
            let alloc = match caller.get_export("__alloc") {
                Some(Extern::Func(alloc)) => alloc,
                _ => panic!(
                    "the module should export __alloc: it is the one allocator \
                     over the heap, and a host string cannot be placed without it"
                ),
            };
            let mut results = [wasmi::Val::I32(0)];
            alloc
                .call(
                    &mut *caller,
                    &[wasmi::Val::I32(needed as i32)],
                    &mut results,
                )
                .expect("__alloc should hand out a block for a host string");
            let wasmi::Val::I32(ptr) = results[0] else {
                panic!("__alloc returns one i32 pointer");
            };
            ptr as usize
        }
        HostAlloc::LegacyEndOfMemory => {
            // The pre-fix placement, kept so `legacy_...` below can prove this
            // is the cursor that corrupted host strings. Sized before taking
            // the mutable view, since growing reallocates the buffer and any
            // outstanding borrow of it would dangle.
            let memory = match caller.get_export("memory") {
                Some(Extern::Memory(memory)) => memory,
                _ => panic!("module did not export its memory"),
            };
            let available = memory.data(&*caller).len();
            let start = match caller.data().host_cursor {
                0 => available,
                cursor => cursor,
            };
            if start + needed > available {
                let shortfall = start + needed - available;
                let pages = shortfall.div_ceil(65536) as u64;
                memory
                    .grow(&mut *caller, pages)
                    .expect("memory should grow to hold the host string");
            }
            caller.data_mut().host_cursor = start + needed;
            start
        }
    };

    let memory = match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };
    let bytes = memory.data_mut(&mut *caller);
    assert!(
        start + needed <= bytes.len(),
        "__alloc must return a block inside memory: {start} + {needed} vs {}",
        bytes.len()
    );
    bytes[start..start + payload.len()].copy_from_slice(payload);
    bytes[start + payload.len()] = 0;
    start as i32
}

/// Run an ASTRIXA program end to end and return everything it printed.
fn run(source: &str) -> String {
    run_with_answers(source, HostAnswers::default())
}

/// What one run leaves behind.
///
/// The output, the module's linear memory as it stands *after* the call, and
/// the error if the call did not return. Memory is included because a trap ends
/// the program without unwinding the store: for a program that was stopped by a
/// bounds check, this is the only way to see what the rejected access did not
/// touch.
struct RunOutcome {
    output: String,
    memory: Vec<u8>,
    error: Option<String>,
}

impl RunOutcome {
    /// The run, or a panic saying how it failed and what it had printed.
    fn expect_success(self, source: &str) -> String {
        if let Some(error) = &self.error {
            panic!(
                "main should run to completion: {error}\n--- partial output ---\n{}\n--- source ---\n{source}",
                self.output
            );
        }
        self.output
    }

    /// The run, or a panic saying it was expected to trap and did not.
    ///
    /// The outcome itself comes back, because the interesting half of a trapped
    /// run is what the trap left behind in memory.
    fn expect_trap(self, source: &str) -> Self {
        if self.error.is_none() {
            panic!(
                "main was expected to trap but ran to completion\n--- output ---\n{}\n--- source ---\n{source}",
                self.output
            );
        }
        self
    }
}

/// Every 4-byte little-endian word of `memory`, for a test that wants to look
/// for a value rather than for an address it does not know.
fn words(memory: &[u8]) -> Vec<i32> {
    let (chunks, _remainder) = memory.as_chunks::<4>();
    chunks.iter().map(|c| i32::from_le_bytes(*c)).collect()
}

/// The first offset at which `needle` appears in `haystack`, if at all.
fn find_words(haystack: &[i32], needle: &[i32]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// As [`run`], but with the host's AI answers under the test's control.
///
/// A mock that always says the same thing cannot show that a program's decision
/// depends on what it was told. Overriding the answer is what turns "this
/// output matches a transcript" into "this output follows the input".
fn run_with_answers(source: &str, answers: HostAnswers) -> String {
    run_program(source, answers).expect_success(source)
}

/// As [`run`], but the whole [`RunOutcome`] comes back: the run may trap, and
/// its output and memory are worth having either way.
fn run_program(source: &str, answers: HostAnswers) -> RunOutcome {
    run_program_with_alloc(source, answers, HostAlloc::Shared)
}

/// As [`run_program`], with the host's placement strategy under the test's
/// control. [`HostAlloc::LegacyEndOfMemory`] is how the host placed strings
/// before the shared allocator existed, and it is only ever used to prove that
/// placement corrupts them.
fn run_program_with_alloc(source: &str, answers: HostAnswers, alloc: HostAlloc) -> RunOutcome {
    let (mut store, instance) = instantiate(source, answers, alloc);

    let call = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("module should export main")
        .call(&mut store, ());

    let output = store.data().output.clone();
    let error = call.err().map(|e| e.to_string());

    // Memory is read after the call rather than through the caller, because the
    // interesting case is a call that did not come back: a trap leaves the store
    // exactly as it was, so this is the memory the rejected access did not
    // reach.
    let memory = match instance.get_export(&store, "memory") {
        Some(Extern::Memory(memory)) => memory.data(&store).to_vec(),
        _ => Vec::new(),
    };

    RunOutcome {
        output,
        memory,
        error,
    }
}

/// Compile and instantiate, but do not call `main`.
///
/// A test that wants to drive the exports directly - `__alloc` above all,
/// since that is the one allocator over the heap - needs the store and the
/// instance without a run having consumed them.
fn instantiate(
    source: &str,
    answers: HostAnswers,
    alloc: HostAlloc,
) -> (Store<HostState>, wasmi::Instance) {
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
            alloc,
            host_cursor: 0,
        },
    );
    let mut linker = <Linker<HostState>>::new(&engine);

    // Mirrors the signature codegen emits for a text import since RFC 0009: one
    // pointer to NUL-terminated bytes. A literal in the data section is stored
    // terminated, and a host builtin returns a pointer to a terminated buffer, so
    // both arrive in this shape - which is why these reuse `decode_c_string` and
    // the `print_str`/`print_cstr` pair they replace no longer exists.
    wrap!(linker, "print_text", print_cstr);
    wrap!(linker, "println_text", println_cstr);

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
    // NUL-terminated buffer, exactly as the literals above are, so
    // `print_text` covers both and there is no separate `print_cstr` to
    // register - codegen stopped emitting that name when the two collapsed.

    // The AI builtins return a host string. Registering them here lets the
    // tests below drive a program that uses them without depending on the
    // Node runtime.
    //
    // One pointer, not two: since RFC 0009 every text import takes a pointer to
    // NUL-terminated bytes, and these are no more of an exception than `keccak`
    // is. The two arities used to differ here, and the test host had to track
    // which was which.
    wrap!(
        linker,
        "ai_generate",
        |mut caller: Caller<'_, HostState>, _ptr: i32| {
            let text = caller.data().answers.generation.clone();
            write_host_string(&mut caller, &text)
        },
    );
    wrap!(
        linker,
        "ai_classify",
        |mut caller: Caller<'_, HostState>, _ptr: i32| {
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

    // Loop lowering emits a per-iteration gas meter (`env.gas_charge(i32)`).
    // These execution tests assert program output/memory/termination behavior,
    // not gas accounting, so a no-op test-only stub is sufficient and does not
    // affect existing assertions.
    wrap!(linker, "gas_charge", |_amount: i32| {});

    // Text equality, as codegen declares it since RFC 0009: two pointers to
    // NUL-terminated strings, rather than four values as two `(ptr, len)` pairs.
    // The `a_len != b_len` short-circuit went with the lengths - finding the end of
    // each buffer is what the scan does anyway - and the out-of-range `read`
    // helper with it, since a NUL scan is bounded by the memory it is scanning.
    wrap!(linker, "string_eq", |caller: Caller<'_, HostState>,
                                a_ptr: i32,
                                b_ptr: i32|
     -> i32 {
        i32::from(decode_c_string(&caller, a_ptr) == decode_c_string(&caller, b_ptr))
    },);

    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate against the provided imports");

    (store, instance)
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
fn division_prints_as_a_number() {
    // `check_expr` has always known a division is an `Int`; `infer_type_in` did
    // not, and lowering asks the latter to choose between the number and the
    // text import. `Unknown` fell through to text, so the quotient was handed
    // to `println_text` as an address and the line came out empty — a valid
    // module printing the wrong thing, which no amount of validation would
    // have found. Both spellings, because the direct one is what a person
    // writes and the variable one is what the two disagree about: the operand
    // is the same either way, and only the expression's own arm was missing.
    let output = run(r#"
        fn main {
            println(10 / 2)
        }
        "#);
    assert_eq!(
        output, "5\n",
        "a division printed directly should be its quotient"
    );

    let output = run(r#"
        fn main {
            let a = 10
            let b = 2
            let quotient = a / b
            println(quotient)
        }
        "#);
    assert_eq!(
        output, "5\n",
        "a division bound to a name should be its quotient"
    );
}

#[test]
fn match_result_prints_as_a_number() {
    // The same shape as the division above, one arm further along: a `match` was
    // not in `infer_type_in` either, so `println(match …)` chose the text import
    // for an integer. The arm bodies decide the type, and they agree here.
    let output = run(r#"
        fn main {
            let x = 1
            println(match x {
                1 => 10
                _ => 20
            })
        }
        "#);
    assert_eq!(output, "10\n");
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
fn a_value_call_in_an_if_body_leaves_nothing_behind() {
    // The regression for a value left on the operand stack by an expression
    // statement. An `if` is a bare `if` with no result type, so its body has to
    // leave the stack exactly as it found it, and an expression statement is
    // the one statement that pushes a value nobody consumes.
    //
    // A call is the case that looks harmless and is not: every generated
    // function is `(result i32)`, so a function with no `return` still hands
    // back lowering's `i32.const 0`, and the call leaves that on the stack.
    // The module then failed validation with "expected 0 elements on the stack
    // for fallthru", which is a compile-time shape of failure that only
    // appeared when the module was instantiated.
    let output = run(r#"
        fn log(n) {
            println(n)
        }
        fn main {
            if 1 == 1 {
                log(1)
            }
            println(7)
        }
        "#);
    assert_eq!(output, "1\n7\n");
}

#[test]
fn an_arithmetic_expression_statement_in_an_if_body_leaves_nothing_behind() {
    // The same failure without a call: `1 + 2` is an expression, the parser
    // accepts one as a statement, and lowering pushed it and walked away.
    let output = run(r#"
        fn main {
            if 1 == 1 {
                1 + 2
            }
            println(7)
        }
        "#);
    assert_eq!(output, "7\n");
}

#[test]
fn a_match_expression_statement_in_an_if_body_leaves_nothing_behind() {
    // A `match` is an expression, and lowering ends it by loading the result
    // out of its temporary — so as a statement it leaves a value the same way
    // an arithmetic one does.
    let output = run(r#"
        fn main {
            let x = 1
            if 1 == 1 {
                match x {
                    1 => 10
                    _ => 20
                }
            }
            println(7)
        }
        "#);
    assert_eq!(output, "7\n");
}

#[test]
fn an_else_branch_drops_the_value_it_leaves() {
    // The `else` half is a separate `end` with the same rule, so it needs its
    // own case rather than being covered by the `if`. The leaking expression
    // comes first so the branch's `end` has to find it and discard it, and the
    // `println` after it is what shows the branch was the one taken.
    let output = run(r#"
        fn main {
            if 1 == 2 {
                println(1)
            } else {
                1 + 2
                println(2)
            }
            println(7)
        }
        "#);
    assert_eq!(output, "2\n7\n");
}

#[test]
fn a_void_call_in_an_if_body_is_not_given_an_extra_drop() {
    // The other half of the fix, and the case an unconditional `drop` would
    // break. `println` is a host import with no result, so nothing is on the
    // stack after it and a `drop` there would be a new validation error where
    // there was a working program. `leaves_value` is what keeps them apart.
    let output = run(r#"
        fn main {
            if 1 == 1 {
                println(1)
            } else {
                println(2)
            }
        }
        "#);
    assert_eq!(output, "1\n");
}

#[test]
fn an_if_nested_in_a_while_body_drops_the_value() {
    // The combination that made this visible: a leak at the top level of a
    // function is tolerated by `return`, and one directly in a `while` body is
    // discarded by the back edge — but the `if` inside the loop has its own
    // `end`, and that is where the validator counted the extra operand.
    let output = run(r#"
        fn main {
            let i = 0
            while i < 2 {
                if i == 1 {
                    1 + 2
                }
                i = i + 1
            }
            println(7)
        }
        "#);
    assert_eq!(output, "7\n");
}

#[test]
fn a_nested_if_inside_an_if_body_drops_both_values() {
    // Two `end`s, each needing an empty stack, and a drop at each level.
    let output = run(r#"
        fn main {
            if 1 == 1 {
                if 1 == 1 {
                    1 + 2
                }
                3 + 4
            }
            println(7)
        }
        "#);
    assert_eq!(output, "7\n");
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
    // Both operands are pointers to NUL-terminated UTF-8. The imports differ
    // because one call is print and the other is println, not because of origin.
    let output = run(r#"
        fn main {
            print("sentiment: ")
            println(ai.classify("great"))
        }
        "#);
    assert_eq!(output, "sentiment: positive\n");
}

#[test]
fn text_concatenation_accepts_literal_and_host_string_operands() {
    let output = run(r#"
        fn main {
            let answer = "prefix: " + ai.generate("hello")
            println(answer)
            println("a" + "b")
        }
        "#);

    assert_eq!(output, "prefix: a generated answer\nab\n");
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
fn string_concatenation_of_local_values_prints_the_combined_text() {
    let output = run(r#"
        fn main {
            let first = "Hello, "
            let second = "ASTRIXA"
            let message = first + second
            println(message)
        }
        "#);

    assert_eq!(output, "Hello, ASTRIXA\n");
}

#[test]
fn concatenation_handles_empty_and_unicode_strings() {
    let output = run(r#"
        fn main {
            println("" + "")
            println("" + "left")
            println("right" + "")
            println("café🚀" + "世界")
            println(len("café🚀" + "世界"))
        }
        "#);

    assert_eq!(output, "\nleft\nright\ncafé🚀世界\n15\n");

    assert_string_utilities_behave();
}

fn assert_string_utilities_behave() {
    let output = run(r#"
        fn main {
            println(string.contains("hello world", "world"))
            println(string.contains("hello world", "xyz"))
            println(string.contains("hello", ""))
            println(string.contains("", ""))
            println(string.contains("", "a"))
            println(string.contains("ab", "abc"))
            println(string.starts_with("hello", "he"))
            println(string.starts_with("hello", "lo"))
            println(string.starts_with("hello", ""))
            println(string.starts_with("", ""))
            println(string.starts_with("ab", "abc"))
            println(string.ends_with("hello", "lo"))
            println(string.ends_with("hello", "he"))
            println(string.ends_with("hello", ""))
            println(string.ends_with("", ""))
            println(string.ends_with("ab", "abc"))
            println(string.contains("aaaa", "aa"))
            let ok = string.contains("abc", "b")
            println(ok)
            println(string.trim(" \t\r\nhello world \t\r\n"))
            println(len(string.trim(" \t\r\nhello world \t\r\n")))
            println(string.trim(" \t\r\n"))
            println(len(string.trim(" \t\r\n")))
            let original = "  keep  "
            let trimmed = string.trim(original)
            println(original)
            println(trimmed)
            original = " assigned "
            println(string.trim(original))
            println(string.trim("  café🚀  "))
            println(len(string.trim("  café🚀  ")))
            println(string.contains("café🚀世界", "🚀世"))
            let answer = ai.generate("prompt")
            println(string.starts_with(answer, "a generated"))
            println(string.ends_with(answer, "answer"))
            println(string.contains(answer, "generated"))
            println(string.trim("  " + answer + "  "))
        }
        "#);

    assert_eq!(
        output,
        "1\n0\n1\n1\n0\n0\n1\n0\n1\n1\n0\n1\n0\n1\n1\n0\n1\n1\n\
         hello world\n11\n\n0\n  keep  \nkeep\nassigned\ncafé🚀\n9\n1\n\
         1\n1\n1\na generated answer\n"
    );

    assert_string_helpers_trap_on_invalid_pointers();
    assert_string_helper_injection_ignores_marker_text_in_string_literal();
}

fn assert_string_helper_injection_ignores_marker_text_in_string_literal() {
    let source = r#"
        fn main {
            let marker = "(func $__astrixa$internal$str_measure"
            println(string.contains(marker, "str_measure"))
            println(string.trim("  ok  "))
        }
        "#;
    let wat = astrixa::pipeline::compile_to_wat(source, None).expect("should compile");
    for helper in [
        "str_measure",
        "str_is_ascii_space",
        "str_contains",
        "str_starts_with",
        "str_ends_with",
        "str_trim",
    ] {
        let declaration = format!("(func $__astrixa$internal${helper} ");
        assert_eq!(
            wat.matches(&declaration).count(),
            1,
            "expected exactly one `{declaration}` declaration:\n{wat}"
        );
    }
    wat::parse_str(&wat).expect("generated WAT should assemble");
    assert_eq!(run(source), "1\nok\n");
}

fn assert_string_helpers_trap_on_invalid_pointers() {
    let (mut store, instance) = instantiate(
        r#"
        fn text() -> string {
            return "ok"
        }
        fn probe_contains(text: string, needle: string) -> int {
            if string.contains(text, needle) {
                return 1
            }
            return 0
        }
        fn probe_starts(text: string, prefix: string) -> int {
            if string.starts_with(text, prefix) {
                return 1
            }
            return 0
        }
        fn probe_ends(text: string, suffix: string) -> int {
            if string.ends_with(text, suffix) {
                return 1
            }
            return 0
        }
        fn probe_trim(text: string) -> string {
            return string.trim(text)
        }
        fn main {}
        "#,
        HostAnswers::default(),
        HostAlloc::Shared,
    );

    let memory = match instance.get_export(&store, "memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };
    let memory_len = memory.data(&store).len() as i32;

    let text = instance
        .get_typed_func::<(), i32>(&store, "text")
        .expect("text export");
    let valid = text
        .call(&mut store, ())
        .expect("text should return a string");
    let contains = instance
        .get_typed_func::<(i32, i32), i32>(&store, "probe_contains")
        .expect("probe_contains export");
    let starts = instance
        .get_typed_func::<(i32, i32), i32>(&store, "probe_starts")
        .expect("probe_starts export");
    let ends = instance
        .get_typed_func::<(i32, i32), i32>(&store, "probe_ends")
        .expect("probe_ends export");
    let trim = instance
        .get_typed_func::<i32, i32>(&store, "probe_trim")
        .expect("probe_trim export");

    for bad in [memory_len, -1, i32::MAX] {
        for (left, right) in [(bad, valid), (valid, bad)] {
            assert!(
                contains.call(&mut store, (left, right)).is_err(),
                "string.contains({left}, {right}) should trap"
            );
            assert!(
                starts.call(&mut store, (left, right)).is_err(),
                "string.starts_with({left}, {right}) should trap"
            );
            assert!(
                ends.call(&mut store, (left, right)).is_err(),
                "string.ends_with({left}, {right}) should trap"
            );
        }
        assert!(
            trim.call(&mut store, bad).is_err(),
            "string.trim({bad}) should trap"
        );
    }

    {
        let bytes = memory.data_mut(&mut store);
        let tail = bytes.len() - 8;
        for byte in &mut bytes[tail..] {
            *byte = b'a';
        }
    }
    assert!(
        trim.call(&mut store, memory_len - 8).is_err(),
        "string.trim on an unterminated tail string should trap"
    );
}

#[test]
fn concatenated_values_can_be_reused_compared_and_passed_to_functions() {
    let output = run(r#"
        fn wrap(value: string) -> string {
            return "[" + value + "]"
        }
        fn main {
            let message = ""
            message = message + "Hello"
            message = message + ", "
            message = message + "ASTRIXA"
            let wrapped = wrap(message)
            println(wrapped)
            if wrapped == "[Hello, ASTRIXA]" {
                println("equal")
            }
        }
        "#);

    assert_eq!(output, "[Hello, ASTRIXA]\nequal\n");
}

#[test]
fn concatenation_uses_growing_linear_memory_without_truncating_bytes() {
    let left = "a".repeat(35_000);
    let right = "b".repeat(35_000);
    let expected = format!("{left}{right}");
    let source = format!(
        "fn main {{\n\
             let left = \"{left}\"\n\
             let right = \"{right}\"\n\
             let joined = left + right\n\
             if joined == \"{expected}\" {{\n\
                 println(len(joined))\n\
             }} else {{\n\
                 println(0)\n\
             }}\n\
         }}\n"
    );

    assert_eq!(run(&source), "70000\n");
}

#[test]
fn concatenation_accepts_a_host_returned_string() {
    let output = run(r#"
        fn main {
            let generated = ai.generate("a prompt")
            println(generated + "!")
        }
        "#);

    assert_eq!(output, "a generated answer!\n");
}

#[test]
fn concatenation_handles_an_empty_host_string() {
    let output = run_with_answers(
        r#"
        fn main {
            println(ai.generate("a prompt") + "suffix")
        }
        "#,
        HostAnswers {
            generation: String::new(),
            ..HostAnswers::default()
        },
    );

    assert_eq!(output, "suffix\n");
}

#[test]
fn len_of_a_string_literal_is_the_length_of_the_text() {
    // This was a compile error, and the reason it was an error is the whole of
    // RFC 0009: `len` takes a single pointer and reads to the NUL terminator, but
    // a literal used to arrive as a `(ptr, len)` pair with no terminator, so the
    // two did not line up. Before the diagnostic was added it compiled to a module
    // that printed an empty line where the length belonged.
    //
    // A literal is stored NUL-terminated now, so `len` reads it the same way it
    // reads a host string. Asserted by running it, because the failure mode this
    // test was written for was a module that assembled and printed the wrong
    // number.
    let output = run(r#"
        fn main {
            println(len("hello"))
        }
    "#);
    assert_eq!(output, "5\n", "`len(\"hello\")` should be 5");
}

#[test]
fn len_measures_a_host_string_by_reading_to_its_terminator() {
    // The counterpart to the test above, and the one that says a literal and a
    // host string are the same shape: `len` reads to the NUL in both cases.
    //
    // Both texts are spelled out here rather than compared to each other, because
    // the host's answer is whatever `HostAnswers` holds and a test that assumed it
    // would measure the wrong thing - it did, once, and reported a disagreement
    // between two different strings rather than a bug.
    assert_eq!(
        run(r#"
            fn main {
                println(len("hello"))
            }
        "#),
        "5\n"
    );
    assert_eq!(
        run(r#"
            fn main {
                let s = ai.generate("hello")
                println(len(s))
            }
        "#),
        format!("{}\n", "a generated answer".len()),
        "`len` of a host string should be the length of the text the host returned"
    );
}

#[test]
fn a_bound_literal_does_not_borrow_the_next_one_s_pointer() {
    // The regression test for the bug RFC 0009 was written to close, and the only
    // one that could have caught it.
    //
    // `let a = "one"` compiled, was reported as a success, and printed `two`: a
    // literal was a `(ptr, len)` pair, a local held one value, so `local.set`
    // stored the length and left the pointer on the operand stack for the next
    // string operation to pick up. Every module involved validated, which is why
    // `string_locals.rs` asserting that a program *compiles* would not have found
    // it — this runs the program and checks what it prints.
    //
    // The second binding is the whole point. With one literal the leftover pointer
    // is the right one, and it takes a second binding to move it.
    let output = run(r#"
        fn main {
            let a = "one"
            let b = "two"
            println(a)
        }
        "#);
    assert_eq!(
        output, "one\n",
        "`a` should still hold `one` after `b` was declared"
    );
}

#[test]
fn a_literal_survives_a_call_between_the_binding_and_the_print() {
    // The other way the old bug showed up: the pointer left on the stack was
    // disturbed by anything that pushed in between, which turned the module
    // invalid rather than wrong. Both shapes come from the same cause.
    let output = run(r#"
        fn main {
            let a = "one"
            println(42)
            println(a)
        }
        "#);
    assert_eq!(
        output, "42\none\n",
        "the literal should survive an intervening call"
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
fn a_for_loop_iterable_must_be_an_array() {
    let err = astrixa::pipeline::compile_to_wat("fn main { for i in 10 { println(i) } }", None)
        .expect_err("an integer is not an iterable array");

    let message = err.to_string();
    assert!(
        message.contains("'len' expects text, bytes, or an array, got Int"),
        "the diagnostic should identify the invalid iterable, got: {message}"
    );

    astrixa::pipeline::compile_to_wat(
        r#"fn main { for character in "text" { println(character) } }"#,
        None,
    )
    .expect_err("a text value is not an iterable array");
}

#[test]
fn for_in_iterates_integer_and_text_arrays() {
    let output = run(include_str!("../../examples/array_iteration.ax"));

    assert_eq!(output, "16\nreview\napprove\n");
}

#[test]
fn for_in_continue_advances_and_break_exits() {
    let output = run(r#"
        fn main {
            let values = [1, 2, 3, 4, 5]
            let total = 0
            for value in values {
                if value == 2 {
                    continue
                }
                if value == 5 {
                    break
                }
                total = total + value
            }
            println(total)
        }
        "#);

    assert_eq!(output, "8\n");
}

#[test]
fn for_in_requires_a_type_for_empty_arrays() {
    let err = astrixa::pipeline::compile_to_wat("fn main { for value in [] { println(0) } }", None)
        .expect_err("the compiler cannot infer the element type of an empty array");

    assert!(
        err.to_string().contains("nothing has said what is in it"),
        "the diagnostic should explain why an empty array cannot be indexed: {err}"
    );

    assert_eq!(
        run(
            "fn main { let values: array = []; for value in values { println(value) } println(1) }"
        ),
        "1\n"
    );
}

#[test]
fn for_in_evaluates_its_array_expression_once() {
    let output = run(r#"
        fn item(value) {
            println(value)
            return value
        }
        fn main {
            for value in [item(1), item(2)] {
                println(value)
            }
        }
        "#);

    assert_eq!(output, "1\n2\n1\n2\n");
}

#[test]
fn nested_for_in_control_flow_stays_with_the_inner_loop() {
    let output = run(r#"
        fn main {
            let sentinel = 99
            let outer = [1, 2]
            let inner = [10, 20, 30]
            for outer_value in outer {
                for inner_value in inner {
                    if inner_value == 10 {
                        continue
                    }
                    if inner_value == 30 {
                        break
                    }
                    println(inner_value)
                }
                println(outer_value)
            }
            println(sentinel)
        }
        "#);

    assert_eq!(output, "20\n1\n20\n2\n99\n");
}

#[test]
fn nested_integer_for_in_restores_shadowed_loop_variables() {
    let output = run(r#"
        fn main {
            let value = 99
            let outer = [1, 2]
            let inner = [10, 20, 30]
            for value in outer {
                for value in inner {
                    if value == 10 {
                        continue
                    }
                    if value == 30 {
                        break
                    }
                    println(value)
                }
                println(value)
            }
            println(value)
        }
        "#);

    assert_eq!(output, "20\n1\n20\n2\n99\n");
}

#[test]
fn nested_text_for_in_restores_shadowed_loop_variables() {
    let output = run(r#"
        fn main {
            let value = "before"
            let outer = ["first", "second"]
            let inner = ["inner-a", "inner-b"]
            for value in outer {
                for value in inner {
                    println(value)
                }
                println(value)
            }
            println(value)
        }
        "#);

    assert_eq!(
        output,
        "inner-a\ninner-b\nfirst\ninner-a\ninner-b\nsecond\nbefore\n"
    );
}

#[test]
fn nested_for_in_shadowing_keeps_typechecking_and_lowering_in_sync() {
    let output = run(r#"
        fn main {
            let value = "before"
            let numbers = [1, 2]
            let words = ["skip", "keep"]
            for value in numbers {
                for value in words {
                    if value == "skip" {
                        continue
                    }
                    println(value)
                }
                println(value)
            }
            println(value)
        }
        "#);

    assert_eq!(output, "keep\n1\nkeep\n2\nbefore\n");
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
    // Deliberately not reading `a[0]`. An empty array has no element zero, so
    // that read is out of bounds - and it is now a trap rather than whatever
    // happened to be in memory. A test that depended on the old value would have
    // been asserting on a coincidence.
    let output = run(r#"
        fn main {
            let before = [1, 2, 3]
            let a = []
            let after = [7, 8, 9]
            let rows = [[], [5]]
            let empty_rows = [[], []]
            println(before[0])
            println(after[0])
            println(len(rows[0]))
            println(rows[1][0])
            println(len(empty_rows[0]))
        }
        "#);

    assert_eq!(output, "1\n7\n0\n5\n0\n");
}

// ------------------------------------------------------------- bounds checks

#[test]
fn the_first_and_the_last_index_are_in_range() {
    // Both ends, both directions. A check spelled `index > len` admits the last
    // element and refuses nothing useful, one spelled `index >= len + 1` refuses
    // nothing at all, and an off-by-one in the address arithmetic reads the
    // header instead of the first element - which is why the middle element is
    // printed too, to show the ends are not being answered by something else.
    let output = run(r#"
        fn main {
            let a = [10, 20, 30]
            a[0] = 11
            a[2] = 33
            println(a[0])
            println(a[1])
            println(a[2])
        }
        "#);

    assert_eq!(output, "11\n20\n33\n");
}

#[test]
fn reading_at_the_array_length_traps() {
    // `a[3]` on a three-element array. The address it would compute - base + 4 +
    // 3 * 4 - is a real address inside the module's memory, so without the check
    // this reads whatever happens to be there and prints it: in this program
    // nothing has been allocated after `a`, so the answer is `0` - an answer
    // rather than a failure. The output before the read is kept to show the trap
    // came from the read and not from anything earlier.
    let source = r#"
        fn main {
            let a = [1, 2, 3]
            println(a[0])
            println(a[3])
        }
        "#;

    let outcome = run_program(source, HostAnswers::default()).expect_trap(source);
    assert_eq!(outcome.output, "1\n", "only the in-range read should print");

    for access in ["matrix[2][0]", "matrix[0][2]"] {
        let source =
            format!("fn main {{ let matrix = [[1, 2], [3, 4]] println(matrix[0][0]) {access} }}");
        let outcome = run_program(&source, HostAnswers::default()).expect_trap(&source);
        assert_eq!(outcome.output, "1\n", "only the in-range read should print");
    }
}

#[test]
fn writing_at_the_array_length_traps_and_the_neighbour_is_untouched() {
    // The same index, on the other side. `a[3] = v` would land on the first word
    // past `a`, which is `b`'s length header: a store that succeeds and
    // corrupts a neighbouring array, silently. So the assertion is not only that
    // the program stopped, but that `b` still reads exactly what the literal
    // put there and that the rejected value reached no memory at all.
    let source = r#"
        fn main {
            let a = [1, 2, 3]
            let b = [7, 8, 9]
            a[3] = 999999
        }
        "#;

    let outcome = run_program(source, HostAnswers::default()).expect_trap(source);
    let memory = words(&outcome.memory);

    assert!(
        find_words(&memory, &[3, 7, 8, 9]).is_some(),
        "the neighbouring array should still be a length of 3 followed by 7, 8, 9:\n{memory:?}"
    );
    assert!(
        !memory.contains(&999999),
        "the rejected write should not have landed anywhere in memory:\n{memory:?}"
    );

    let nested_source = r#"
        fn main {
            let matrix = [[1, 2], [7, 8]]
            matrix[0][2] = 999999
        }
        "#;
    let nested_outcome =
        run_program(nested_source, HostAnswers::default()).expect_trap(nested_source);
    let nested_memory = words(&nested_outcome.memory);
    assert!(find_words(&nested_memory, &[2, 7, 8]).is_some());
    assert!(!nested_memory.contains(&999999));
}

#[test]
fn reading_a_negative_index_traps() {
    // Without the check `a[-1]` computes base + 4 + (-1 * 4) = base, so it reads
    // the array's own length word and prints `3` - an answer, not a failure.
    let source = r#"
        fn main {
            let a = [1, 2, 3]
            println(a[-1])
        }
        "#;

    let outcome = run_program(source, HostAnswers::default()).expect_trap(source);
    assert_eq!(
        outcome.output, "",
        "a rejected read should print nothing at all"
    );
}

#[test]
fn writing_a_negative_index_traps_and_writes_nothing() {
    // The write form of the same index. `-1` targets the length header, so the
    // check has to fire before the address exists: the assertion that the value
    // appears nowhere in memory is what says it never did.
    let source = r#"
        fn main {
            let a = [1, 2, 3]
            println(a[0])
            a[-1] = 999999
        }
        "#;

    let outcome = run_program(source, HostAnswers::default()).expect_trap(source);
    assert_eq!(
        outcome.output, "1\n",
        "only the read before the write should print"
    );

    let memory = words(&outcome.memory);
    assert!(
        find_words(&memory, &[3, 1, 2, 3]).is_some(),
        "the array should still be a length of 3 followed by 1, 2, 3:\n{memory:?}"
    );
    assert!(
        !memory.contains(&999999),
        "the rejected write should not have landed anywhere in memory:\n{memory:?}"
    );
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
        fn nested_value(matrix) {
            return matrix[1][0]
        }
        fn row_value(row) {
            return row[1]
        }
        fn main {
            let a = [1, 2, 3, 4]
            println(total(a, 4))
            let b = [10, 20]
            println(total(b, 2))
            let matrix = [[5, 6], [7, 8]]
            println(nested_value(matrix))
            println(row_value(matrix[0]))
        }
        "#);

    assert_eq!(output, "10\n30\n7\n6\n");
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
fn a_program_whose_literals_exceed_one_page_still_runs() {
    // The data segment has to fit the bounds the module declares for its own
    // memory. It used to declare exactly one page no matter how large the data
    // section grew, so a program with more than 64KiB of literals failed at
    // instantiation with `out of bounds memory access` - before `main` ran, so
    // nothing printed and no wrong answer was possible, only a program that
    // would not start.
    //
    // Two long literals that differ only at the end: a layout that dropped,
    // truncated, or overlapped either one shows up as the wrong answer, not as
    // a crash.
    let big = "y".repeat(70000);
    let near_miss = format!("{}z", "y".repeat(69999));
    let output = run(&format!(
        r#"
        fn main {{
            let s = "{big}"
            println(len(s))
            if s == "{big}" {{
                println("literal intact")
            }} else {{
                println("literal wrong")
            }}
            if s == "{near_miss}" {{
                println("collision")
            }} else {{
                println("distinct")
            }}
        }}
        "#
    ));

    assert_eq!(output, "70000\nliteral intact\ndistinct\n");
}

#[test]
fn a_host_string_is_not_written_over_a_literal_past_the_first_page() {
    // The two allocators share one linear memory: the module's bump allocator
    // owns the low addresses and the host hands out strings at the end of
    // memory. A *fixed* host offset would be inside the data section as soon as
    // the data grew past it, so the host's answer would overwrite the middle of
    // a literal - and `println(s)` would print the host's text where the
    // literal's bytes belonged.
    //
    // The host call comes first so its write is the first thing that could
    // land wrongly, then the whole literal is printed and compared byte for
    // byte.
    let answer = "host answer";
    let big = "y".repeat(70000);
    let source = format!(
        r#"
        fn main {{
            let g = ai.generate("hi")
            let s = "{big}"
            println(s)
            println(len(g))
        }}
        "#
    );
    let output = run_with_answers(
        &source,
        HostAnswers {
            generation: answer.to_string(),
            classification: "positive".to_string(),
        },
    );

    assert_eq!(output, format!("{big}\n{}\n", answer.len()));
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
fn a_literal_that_mixes_integers_and_text_is_rejected() {
    // RFC 0010 gave an array an element type, and text is one of the two it may
    // hold. What is refused is the *mix*, reported where the literal is written:
    // an array has one element type, and `[1, "two"]` declares two.
    let err = astrixa::pipeline::compile_to_wat("fn main { let a = [1, \"two\"] }", None)
        .expect_err("an array holds one element type");

    assert!(
        err.to_string()
            .contains("array elements must all be the same type"),
        "got: {err}"
    );

    for source in [
        r#"fn main { let a = [[1], ["two"]] }"#,
        r#"fn main { let a = [[1]] a[0] = ["two"] }"#,
        r#"fn main { let a = [[1]] a[0][0] = "two" }"#,
    ] {
        astrixa::pipeline::compile_to_wat(source, None)
            .expect_err("nested array element types must remain consistent");
    }
}

#[test]
fn nested_arrays_can_be_built_indexed_and_assigned() {
    let output = run(r#"
        fn main {
            let matrix = [[1, 2], [3, 4]]
            println(matrix[0][0])
            println(matrix[1][1])
            matrix[0][1] = 9
            matrix[1] = [7, 8]
            println(matrix[0][1])
            println(matrix[1][0])

            let words = [["one", "two"], ["three"]]
            println(words[0][1])
            println(words[1][0])
            words[1][0] = "changed"
            println(words[1][0])
        }
        "#);

    assert_eq!(output, "1\n4\n9\n7\ntwo\nthree\nchanged\n");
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
        fn identity(matrix: array<array<int>>) -> array<array<int>> {
            return matrix
        }
        fn first_text(matrix: array<array<string>>) -> string {
            return matrix[0][0]
        }
        fn main {
            let a = [1, 2, 3, 4]
            println(total(a, 4))
            let matrix: array<array<int>> = [[5, 6], [7, 8]]
            let copy: array<array<int>> = identity(matrix)
            println(copy[1][0])
            println(first_text([["nested text"]]))
        }
        "#);

    assert_eq!(output, "10\n7\nnested text\n");
}

#[test]
fn a_local_can_declare_its_type() {
    let output = run(r#"
        fn main {
            let t: Int = 0
            let xs: Array = [5, 6]
            let matrix: array<array<int>> = [[1, 2], [3, 4]]
            let words: array<array<string>> = [["left"], ["right"]]
            let empty: array<array<int>> = []
            matrix[1][0] = 9
            println(t + xs[1])
            println(matrix[1][0])
            println(words[1][0])
            println(len(empty))
        }
        "#);

    assert_eq!(output, "6\n9\nright\n0\n");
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

    let nested_err = astrixa::pipeline::compile_to_wat(
        r#"
        fn takes_matrix(matrix: array<array<int>>) {
            println(matrix[0][0])
        }
        fn main {
            takes_matrix([["not an integer"]])
        }
        "#,
        None,
    )
    .expect_err("nested element types must match an annotated parameter");
    assert!(
        nested_err
            .to_string()
            .contains("expects Array of Array of Int, got Array of Array of String"),
        "got: {nested_err}"
    );

    let unsupported =
        astrixa::pipeline::compile_to_wat("fn main { let values: array<float> = [] }", None)
            .expect_err("array annotations do not make float arrays supported");
    assert!(
        unsupported
            .to_string()
            .contains("array type annotations support int, string, or declared record types"),
        "got: {unsupported}"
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

    let nested_err = astrixa::pipeline::compile_to_wat(
        r#"fn main { let rows: array<array<int>> = [["wrong"]] }"#,
        None,
    )
    .expect_err("a text row does not satisfy an integer nested-array annotation");
    assert!(
        nested_err
            .to_string()
            .contains("declared Array of Array of Int but is given Array of Array of String"),
        "got: {nested_err}"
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

// ------------------------------------------- host/module allocator coordination
//
// The host writes strings (`ai.generate`, `ai.classify`, ...) into the
// module's linear memory, and the module allocates arrays and records out of
// the same memory. Two separate bump cursors over one region is the H1
// overlap: the host's cursor started at the end of memory while the module's
// `$heap` started after the static data and grew upward, so enough module
// allocations walked the heap into the host's region and overwrote live host
// strings, which then printed as empty text. The fix is one authority: the
// module exports its `__alloc` and the host asks it for every block. These
// tests pin that down from both sides, and the legacy-placement test proves
// the old cursor is the one that corrupted.

#[test]
fn host_string_survives_a_forest_of_module_allocations() {
    // The reported sequence, step for step: `ai.generate("hello")` writes a
    // host string, enough array allocations follow to grow the module heap
    // past the end of the first page - where the old host cursor placed that
    // string - and only then is the string read back. 12000 arrays of three
    // elements is 192KiB, so the heap crosses 64KiB several times over.
    //
    // `keep` is the module-side witness in the same run: if the shared
    // allocator broke the module's own allocations while sparing the host
    // string, the final line would be wrong instead of the first.
    let output = run(r#"
        fn main {
            let h = ai.generate("hello")
            let keep = [0]
            for i in 0..12000 {
                let v = [i, i + 1, i + 2]
                keep[0] = v[0]
            }
            println(h)
            println(keep[0])
        }
        "#);

    assert_eq!(
        output, "a generated answer\n11999\n",
        "the host string must survive the module heap growing past where the \
         old host cursor placed it"
    );
}

#[test]
fn host_string_is_byte_for_byte_intact_after_module_allocations() {
    // The same run, but the host string is measured rather than merely
    // printed: `len` counts bytes to the first NUL, so an interior overwrite
    // changes it even when the visible prefix still reads correctly, and the
    // equality scans every byte up to the terminator. A print alone could pass
    // on a string whose tail was clobbered past the first difference a human
    // would notice.
    let output = run(r#"
        fn main {
            let h = ai.generate("hello")
            let keep = [0]
            for i in 0..12000 {
                let v = [i, i + 1, i + 2]
                keep[0] = v[0]
            }
            println(len(h))
            if h == "a generated answer" {
                println("intact")
            } else {
                println("corrupt")
            }
            println(keep[0])
        }
        "#);

    assert_eq!(output, "18\nintact\n11999\n");
}

#[test]
fn legacy_end_of_memory_placement_corrupts_host_strings() {
    // The other half of the proof: the same program under the pre-fix
    // placement - host strings at the end of linear memory, module heap
    // growing up from the static data - is exactly the bug these tests exist
    // to catch. The host string does not survive; the module's own array does,
    // because the overlap ran one way (the module heap walked into the host's
    // region, not the reverse).
    //
    // If this ever starts passing, either the corruption moved or the program
    // stopped allocating: either way the shared-allocator tests above have
    // stopped proving anything about the bug they were written for.
    let outcome = run_program_with_alloc(
        r#"
        fn main {
            let h = ai.generate("hello")
            let keep = [0]
            for i in 0..12000 {
                let v = [i, i + 1, i + 2]
                keep[0] = v[0]
            }
            println(h)
            println(keep[0])
        }
        "#,
        HostAnswers::default(),
        HostAlloc::LegacyEndOfMemory,
    )
    .expect_success("the legacy placement corrupts the string, it does not trap");

    let mut lines = outcome.lines();
    let first = lines.next().unwrap_or("");
    assert_ne!(
        first, "a generated answer",
        "the legacy end-of-memory cursor was expected to corrupt the host string \
         as the module heap grew past it, but the string came back intact"
    );
    assert_eq!(
        outcome.lines().last(),
        Some("11999"),
        "the module's own array should be unaffected: the overlap ran from the \
         module heap into the host region, not the other way"
    );
}

#[test]
fn module_allocations_are_not_disturbed_by_host_strings() {
    // The direction the reported bug did *not* run, pinned anyway: arrays
    // allocated before, between and after two host strings. With one shared
    // cursor every region is disjoint by construction; this test is what
    // notices if a future "optimisation" gives the host its own cursor back
    // and the two start interleaving.
    let output = run(r#"
        fn main {
            let a = [11, 22, 33]
            let h1 = ai.generate("one")
            let b = [44, 55, 66]
            let h2 = ai.classify("two")
            println(a[0] + a[1] + a[2])
            println(b[0] + b[1] + b[2])
            println(h1)
            println(h2)
        }
        "#);

    assert_eq!(output, "66\n165\na generated answer\npositive\n");
}

#[test]
fn every_module_exports_the_shared_allocator() {
    // The export is the ABI the hosts rely on. A module without it can only be
    // served by the legacy end-of-memory cursor, which is precisely the
    // placement that corrupts - so its absence has to be a loud failure here,
    // not a silent fallback in a test harness.
    let (store, instance) = instantiate(
        "fn main {\n  println(0)\n}\n",
        HostAnswers::default(),
        HostAlloc::Shared,
    );
    instance
        .get_typed_func::<i32, i32>(&store, "__alloc")
        .expect("every compiled module exports __alloc, the one heap allocator");
}

#[test]
fn alloc_hands_out_aligned_disjoint_blocks_that_keep_their_contents() {
    // The allocator's contract, driven directly rather than through a program:
    // every block is 4-byte aligned, no block overlaps an earlier one, no
    // block lands inside the static data ("floor\0" is 6 bytes, so the heap
    // starts at 8), and a byte written into a block is still there after every
    // later allocation. The last part is the overlap property in its purest
    // form: corruption of an earlier block by a later one is exactly the H1
    // shape, with the host/module distinction removed.
    let (mut store, instance) = instantiate(
        "fn main {\n  println(\"floor\")\n}\n",
        HostAnswers::default(),
        HostAlloc::Shared,
    );
    let alloc = instance
        .get_typed_func::<i32, i32>(&store, "__alloc")
        .expect("module should export __alloc");
    let memory = match instance.get_export(&store, "memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };

    let sizes = [1usize, 2, 3, 4, 5, 7, 8, 13, 16, 64, 100, 1000];
    let mut regions: Vec<(usize, usize, usize)> = Vec::new(); // (ptr, end, size)

    for (index, &size) in sizes.iter().enumerate() {
        let ptr = alloc
            .call(&mut store, size as i32)
            .expect("__alloc should hand out every reasonable size") as usize;

        assert_eq!(ptr % 4, 0, "size {size} came back unaligned at {ptr}");
        assert!(
            ptr >= 8,
            "a block at {ptr} would overlap the static data section"
        );
        assert!(
            regions.iter().all(|&(_, end, _)| ptr >= end),
            "a block at {ptr} (size {size}) overlaps an earlier allocation"
        );

        // Fill the block with a pattern derived from its index, so a later
        // block that overwrote it could not coincidentally match.
        let bytes = memory.data_mut(&mut store);
        for (offset, byte) in bytes[ptr..ptr + size].iter_mut().enumerate() {
            *byte = ((index * 37 + offset) % 251) as u8;
        }
        regions.push((ptr, ptr + size, size));
    }

    // Every earlier pattern is still exactly where it was written.
    let bytes = memory.data(&store);
    for (index, &(ptr, end, size)) in regions.iter().enumerate() {
        for (offset, byte) in bytes[ptr..end].iter().enumerate() {
            assert_eq!(
                *byte,
                ((index * 37 + offset) % 251) as u8,
                "block {index} (at {ptr}, size {size}) was disturbed by a later allocation"
            );
        }
    }
}

#[test]
fn alloc_crosses_page_boundaries_without_gaps_or_overlaps() {
    // 2000 blocks of 50 bytes - each rounded to 52 - is 104KiB, past the
    // initial 64KiB page, so `memory.grow` fires inside the allocator while
    // the test holds pointers into the region below it. Growth must extend the
    // same linear memory: every earlier block stays readable, every later
    // block lands above it, and the views the test took after growth see the
    // same bytes the ones before growth wrote.
    let (mut store, instance) = instantiate(
        "fn main {\n  println(0)\n}\n",
        HostAnswers::default(),
        HostAlloc::Shared,
    );
    let alloc = instance
        .get_typed_func::<i32, i32>(&store, "__alloc")
        .expect("module should export __alloc");
    let memory = match instance.get_export(&store, "memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };

    let mut first_bytes: Vec<(usize, u8)> = Vec::new();
    for i in 0..2000 {
        let ptr = alloc
            .call(&mut store, 50)
            .expect("50 bytes is a small request") as usize;
        assert_eq!(ptr % 4, 0, "allocation {i} came back unaligned at {ptr}");
        if let Some(&(previous_ptr, _)) = first_bytes.last() {
            assert!(
                ptr > previous_ptr,
                "allocation {i} at {ptr} did not follow the previous allocation \
                 at {previous_ptr}"
            );
        }
        let marker = (i % 251) as u8;
        memory.data_mut(&mut store)[ptr] = marker;
        first_bytes.push((ptr, marker));
    }

    assert!(
        memory.data(&store).len() > 65536,
        "104KiB of allocations should have grown memory past one page"
    );
    let bytes = memory.data(&store);
    for (i, &(ptr, marker)) in first_bytes.iter().enumerate() {
        assert_eq!(
            bytes[ptr], marker,
            "block {i} lost its contents after later allocations and growth"
        );
    }
}

#[test]
fn alloc_refuses_a_size_that_would_overflow_rather_than_wrapping() {
    // The rounding guard at the top of `__alloc`. Without it, `n + 3` wraps,
    // the mask rounds the wreckage down to a small block, and the caller is
    // handed a pointer into live data - a silent overlap rather than a
    // failure. Both spellings of "too big": the largest i32, and a negative
    // one, which is an equally huge unsigned size.
    let (mut store, instance) = instantiate(
        "fn main {\n  println(0)\n}\n",
        HostAnswers::default(),
        HostAlloc::Shared,
    );
    let alloc = instance
        .get_typed_func::<i32, i32>(&store, "__alloc")
        .expect("module should export __alloc");

    for size in [i32::MAX, -1] {
        assert!(
            alloc.call(&mut store, size).is_err(),
            "__alloc({size}) should trap, not hand back a wrapped-around pointer"
        );
    }
}
