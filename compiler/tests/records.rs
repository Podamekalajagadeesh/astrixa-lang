//! Records: declaration, construction, field reads and field writes.
//!
//! The compiler had no form that grouped named values, so this is the first
//! thing in the language that holds several slots in one place. See RFC 0004.
//!
//! These tests run the module and read what it printed, rather than checking that
//! it validates. That distinction is the whole point here: a record whose field
//! offsets were all zero would produce a perfectly valid module that printed a
//! plausible wrong number, and `wat_validity.rs` would pass it. Every test below
//! asserts on a value the program computed, and several assert on *two* fields,
//! because a one-field record cannot tell a correct offset from offset 0.
//!
//! The harness is smaller than the one in `execution.rs` on purpose. Nothing here
//! needs a mock AI or a capability, so duplicating that file's host would be
//! duplication with nothing to show for it. It grew one import when RFC 0010 let
//! a field hold text: `println_text`, because a record whose fields can be
//! integers *or* strings has to be printable either way, and which of the two
//! imports a field read chooses is exactly what the type checker decides.

use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

/// What the host collects: everything the program printed.
#[derive(Default)]
struct HostState {
    output: String,
}

/// Read a NUL-terminated string out of the module's memory.
///
/// A field of text holds one pointer, and this is what it points at: the bytes
/// up to the terminator, which is how every literal is stored since RFC 0009.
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
    // A field is one slot whatever it holds, so the same record can print an
    // integer and a string — and which import is used comes from the field's
    // declared type, which is the thing RFC 0010 had to get right.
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

    // These tests check record behavior, not gas accounting.
    linker
        .func_wrap("env", "gas_charge", |_amount: i32| {})
        .expect("gas_charge should register");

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

/// Assert that `source` compiles.
fn accepts(source: &str) {
    astrixa::pipeline::compile_to_wat(source, None)
        .unwrap_or_else(|e| panic!("{e}\n--- source ---\n{source}"));
}

#[test]
fn a_field_holds_the_value_it_was_given() {
    // The baseline. Two fields, not one: a single-field record reads back
    // correctly whether the offset is right or zero.
    let output = run(r#"
        struct Point { x: int, y: int }
        fn main {
            let p = Point { x: 3, y: 4 }
            println(p.x)
            println(p.y)
        }
        "#);
    assert_eq!(output, "3\n4\n");
}

#[test]
fn a_field_is_read_from_its_own_offset() {
    // Every field distinct, and read out of order, so an implementation that
    // returned the first field for every name would produce 10, 10, 10.
    let output = run(r#"
        struct R { a: int, b: int, c: int, d: int }
        fn main {
            let r = R { a: 10, b: 20, c: 30, d: 40 }
            println(r.c)
            println(r.a)
            println(r.d)
            println(r.b)
        }
        "#);
    assert_eq!(output, "30\n10\n40\n20\n");
}

#[test]
fn a_record_with_more_fields_than_there_are_scratch_slots() {
    // Seven fields, against five scratch locals. Construction was split into an
    // allocation and one store per field precisely so this is not a limit; an
    // implementation that popped the values into scratch would have run out here
    // and written past the end of the block.
    let output = run(r#"
        struct Wide { a: int, b: int, c: int, d: int, e: int, f: int, g: int }
        fn main {
            let w = Wide { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7 }
            println(w.a)
            println(w.d)
            println(w.g)
            println(w.a + w.g)
        }
        "#);
    assert_eq!(output, "1\n4\n7\n8\n");
}

#[test]
fn a_field_can_be_written_through_the_record() {
    // Assignment to a field is a different code path from a local: the address
    // has to be computed and the value stored at an offset, not into a slot.
    let output = run(r#"
        struct Counter { n: int, limit: int }
        fn main {
            let c = Counter { n: 0, limit: 10 }
            c.n = 5
            println(c.n)
            c.n = c.n + 1
            println(c.n)
            c.n = 0
            println(c.n)
            // The other field must be untouched by all of that.
            println(c.limit)
        }
        "#);
    assert_eq!(output, "5\n6\n0\n10\n");
}

#[test]
fn a_write_through_one_handle_is_visible_through_another() {
    // Reference semantics, stated as a test because it is the choice most likely
    // to be got wrong: `let q = p` binds the same block, so a write through `q`
    // is seen by `p`. There is no `free` in the allocator, so copying on every
    // binding would leak; see the drawbacks in RFC 0004.
    let output = run(r#"
        struct P { x: int, y: int }
        fn main {
            let p = P { x: 1, y: 2 }
            let q = p
            q.x = 99
            println(p.x)
            println(q.x)
        }
        "#);
    assert_eq!(output, "99\n99\n");
}

#[test]
fn a_record_can_hold_another_record() {
    // A field holding a record is a pointer in a slot, so `o.inner.n` is two
    // loads. A one-level implementation - reading the outer field and calling it
    // the answer - would print the address instead of 5.
    let output = run(r#"
        struct Inner { n: int }
        struct Outer { tag: int, inner: Inner }
        fn main {
            let o = Outer { tag: 99, inner: Inner { n: 5 } }
            println(o.tag)
            println(o.inner.n)
        }
        "#);
    assert_eq!(output, "99\n5\n");
}

#[test]
fn a_record_crosses_a_function_boundary_in_both_directions() {
    // One slot, so a record is passed and returned like any other value. Reading
    // its fields in the callee is what proves the address arrived intact.
    let output = run(r#"
        struct Point { x: int, y: int }
        fn shift(p: Point, by: int) {
            return Point { x: p.x + by, y: p.y + by }
        }
        fn echo(p) {
            return p
        }
        fn forward_record() {
            return make_record()
        }
        fn forward_grid() {
            return make_grid()
        }
        fn make_record() -> Point {
            return Point { x: 6, y: 7 }
        }
        fn make_grid() -> array<array<Point>> {
            return [[Point { x: 8, y: 9 }]]
        }
        fn main {
            let a = Point { x: 1, y: 2 }
            let b = shift(a, 10)
            let inferred = echo(a)
            let inferred_literal = echo(Point { x: 4, y: 5 })
            println(b.x)
            println(b.y)
            println(inferred.x)
            println(inferred_literal.y)
            println(forward_record().x)
            println(forward_grid()[0][0].y)
            // `a` is its own block and is unchanged.
            println(a.x)
        }
        "#);
    assert_eq!(output, "11\n12\n1\n5\n6\n9\n1\n");
}

#[test]
fn field_order_in_the_literal_does_not_matter() {
    // Named, not positional, and the offsets come from the declaration rather
    // than from the order written. A literal and its reverse are the same record.
    let output = run(r#"
        struct R { a: int, b: int, c: int }
        fn main {
            let r = R { a: 1, c: 3, b: 2 }
            println(r.a)
            println(r.b)
            println(r.c)
        }
        "#);
    assert_eq!(output, "1\n2\n3\n");
}

#[test]
fn two_records_with_the_same_fields_are_not_interchangeable() {
    // Nominal, not structural. Two declarations with identical fields are still
    // different types, so a value of one cannot be passed where the other is
    // expected - which is what a reader of the syntax might assume, since only
    // the *names* would have to differ for this to be a surprise.
    let msg = error_for(
        r#"
        struct A { x: int }
        struct B { x: int }
        fn takes_b(b: B) { println(b.x) }
        fn main {
            let a = A { x: 1 }
            takes_b(a)
        }
        "#,
    );
    assert!(
        msg.contains("argument 0 of function 'takes_b' expects B, got A"),
        "unexpected message: {msg}"
    );

    let inferred_mismatch = error_for(
        r#"
        struct A { x: int }
        struct B { x: int }
        fn read_x(value) { return value.x }
        fn main {
            let a = A { x: 1 }
            let b = B { x: 2 }
            println(read_x(a))
            println(read_x(b))
        }
        "#,
    );
    assert!(
        inferred_mismatch.contains("argument 0 of function 'read_x' expects A, got B"),
        "unexpected message: {inferred_mismatch}"
    );

    let forward_mismatch = error_for(
        r#"
        struct A { x: int }
        struct B { x: int }
        fn call_later() { return takes_b(A { x: 1 }) }
        fn takes_b(value: B) -> B { return value }
        fn main { }
        "#,
    );
    assert!(
        forward_mismatch.contains("argument 0 of function 'takes_b' expects B, got A"),
        "unexpected message: {forward_mismatch}"
    );
}

#[test]
fn a_field_of_one_record_is_not_a_field_of_another() {
    // Reading is checked against the record's own declaration, not merely allowed
    // because the name exists somewhere. `b.x` is an Int field and legal; adding
    // it to `a.x` is adding two integers, so this is the pair of facts that shows
    // the nominal rule is about the record, not the field.
    accepts(
        r#"
        struct A { x: int }
        struct B { x: int }
        fn main {
            let a = A { x: 1 }
            let b = B { x: 2 }
            println(b.x + a.x)
        }
        "#,
    );
}

#[test]
fn arrays_of_records_preserve_nominal_types_and_pointer_values() {
    let output = run(r#"
        struct Point { x: int, y: int }
        struct Other { x: int }
        struct Board { points: array<Point> }

        fn identity(points: array<Point>) -> array<Point> {
            return points
        }

        fn first_x(grid: array<array<Point>>) -> int {
            return grid[0][0].x
        }

        fn first_unannotated(points) {
            return points[0].x
        }

        fn main {
            let points: array<Point> = [
                Point { x: 1, y: 2 },
                Point { x: 3, y: 4 }
            ]
            let alias: array<Point> = identity(points)
            println(alias[0].x)
            alias[0].y = 9

            let same = alias[0]
            same.x = 8
            println(points[0].x)

            alias[1] = Point { x: 5, y: 6 }
            for point in alias {
                println(point.x)
            }

            let grid: array<array<Point>> = [
                [Point { x: 11, y: 12 }],
                [Point { x: 13, y: 14 }]
            ]
            println(first_x(grid))
            println(grid[1][0].y)
            println(first_unannotated([Point { x: 15, y: 16 }]))

            let board = Board { points: points }
            println(board.points[0].y)

            let empty: array<Point> = []
            println(len(empty))
        }
        "#);
    assert_eq!(output, "1\n8\n8\n5\n11\n14\n15\n9\n0\n");

    let mismatched_annotation = error_for(
        r#"
        struct Point { x: int }
        struct Other { x: int }
        fn main {
            let points: array<Point> = [Other { x: 1 }]
        }
        "#,
    );
    assert!(
        mismatched_annotation.contains("declared Array of Point but is given Array of Other"),
        "unexpected message: {mismatched_annotation}"
    );

    let mixed_records = error_for(
        r#"
        struct Point { x: int }
        struct Other { x: int }
        fn main {
            let values = [Point { x: 1 }, Other { x: 2 }]
        }
        "#,
    );
    assert!(
        mixed_records.contains("array elements must all be the same type")
            && mixed_records.contains("expected Point, found Other"),
        "unexpected message: {mixed_records}"
    );

    let unknown_nested_record = error_for("fn main { let values: array<array<Missing>> = [] }\n");
    assert!(
        unknown_nested_record.contains("unknown type 'Missing'"),
        "unexpected message: {unknown_nested_record}"
    );

    let unknown_record_parameter = error_for("fn take(values: array<Missing>) { }\nfn main { }\n");
    assert!(
        unknown_record_parameter.contains("unknown type 'Missing'")
            && unknown_record_parameter.contains("parameter 'values' of 'take'"),
        "unexpected message: {unknown_record_parameter}"
    );

    let unknown_record_return =
        error_for("fn make() -> array<Missing> { return [] }\nfn main { }\n");
    assert!(
        unknown_record_return.contains("unknown type 'Missing'")
            && unknown_record_return.contains("return type of 'make'"),
        "unexpected message: {unknown_record_return}"
    );

    let wrong_element_assignment = error_for(
        r#"
        struct Point { x: int }
        struct Other { x: int }
        fn main {
            let points: array<Point> = [Point { x: 1 }]
            points[0] = Other { x: 2 }
        }
        "#,
    );
    assert!(
        wrong_element_assignment.contains("array elements are Point, given Other"),
        "unexpected message: {wrong_element_assignment}"
    );
}

#[test]
fn a_field_may_be_declared_before_its_record_is() {
    // Declarations are registered before anything is checked, so order in the
    // file does not matter. A program that had to declare before use would be
    // a rule nobody would remember.
    accepts(
        r#"
        struct Outer { inner: Inner }
        struct Inner { n: int }
        fn main {
            let o = Outer { inner: Inner { n: 3 } }
            println(o.inner.n)
        }
        "#,
    );
}

#[test]
fn a_module_call_is_still_a_module_call() {
    // `a.b(...)` and `a.b` are the two readings of a dot, and the parenthesis is
    // what separates them. If the field reading had won, every import would break
    // - and if the call reading had, `p.x` would try to call a field.
    let (_, files) = astrixa::pipeline::compile_to_wat_with_search_paths(
        r#"
        import "math"
        fn main { println(math.add(1, 2)) }
        "#,
        None,
        &[std::path::PathBuf::from("../stdlib")],
    )
    .expect("a qualified call is still a call");
    assert!(
        files.iter().any(|f| f.contains("math")),
        "math should resolve"
    );
}

#[test]
fn a_condition_is_still_a_condition() {
    // The regression this cost. `if ok { ... }` is an identifier followed by a
    // brace, which is the same shape a record literal starts with, so the parser
    // needs two more tokens to tell them apart. Implemented on the brace alone,
    // it broke `examples/ai_transaction_approval.ax`.
    //
    // The match arm produces a value because an arm whose body is a void call is
    // a separate pre-existing bug, unrelated to records: the lowering stores an
    // arm result that a void call never leaves, and the module fails validation.
    let output = run(r#"
        struct P { ok: int }
        fn main {
            let p = P { ok: 1 }
            if p.ok {
                println(1)
            } else {
                println(0)
            }
            let i = 0
            while i < 2 {
                println(i)
                i = i + 1
            }
            let x = 2
            let m = match x {
                2 => 20
                _ => 99
            }
            println(m)
        }
        "#);
    assert_eq!(output, "1\n0\n1\n20\n");
}

#[test]
fn a_field_may_be_read_in_a_condition() {
    // The combination of the two: a record field as a condition, which is the
    // shape a contract's `if msg.sender == owner` would have.
    let output = run(r#"
        struct State { ready: int }
        fn main {
            let s = State { ready: 0 }
            if s.ready == 0 {
                println(10)
            } else {
                println(20)
            }
            s.ready = 1
            if s.ready == 0 {
                println(10)
            } else {
                println(20)
            }
        }
        "#);
    assert_eq!(output, "10\n20\n");
}

#[test]
fn an_undeclared_record_is_rejected() {
    let msg = error_for("fn main {\n  let p = Point { x: 1 }\n  println(p.x)\n}\n");
    assert!(
        msg.contains("no record named 'Point' is declared"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_the_record_does_not_declare_is_rejected() {
    let msg = error_for(
        r#"
        struct P { x: int }
        fn main {
            let p = P { x: 1, y: 2 }
            println(p.x)
        }
        "#,
    );
    assert!(
        msg.contains("'P' has no field 'y'"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_left_out_is_rejected_rather_than_defaulted() {
    // The one that matters most. A missing field that defaulted to zero would be
    // a value that looks right and is not - the same shape of failure this
    // language keeps refusing to produce, in a new place.
    let msg = error_for(
        r#"
        struct P { x: int, y: int }
        fn main {
            let p = P { x: 1 }
            println(p.x)
        }
        "#,
    );
    assert!(
        msg.contains("field 'P.y' is not given"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_given_twice_is_rejected() {
    let msg = error_for(
        r#"
        struct P { x: int, y: int }
        fn main {
            let p = P { x: 1, y: 2, x: 3 }
            println(p.x)
        }
        "#,
    );
    assert!(
        msg.contains("field 'x' is given twice"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_given_the_wrong_type_is_rejected() {
    let msg = error_for(
        r#"
        struct P { flag: int }
        fn main {
            let p = P { flag: true }
            println(p.flag)
        }
        "#,
    );
    assert!(
        msg.contains("field 'P.flag' is Int, given Bool"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_read_from_something_that_is_not_a_record_is_rejected() {
    let msg = error_for("fn main {\n  let x = 5\n  println(x.field)\n}\n");
    assert!(
        msg.contains("it is not a record"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_write_to_something_that_is_not_a_record_is_rejected() {
    let msg = error_for("fn main {\n  let x = 5\n  x.field = 1\n  println(x)\n}\n");
    assert!(
        msg.contains("it is not a record"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_type_must_be_annotated() {
    // There is nothing to infer from. A field's position in the block is its
    // address, and the block's size is fixed before any value of the record
    // exists, so a missing annotation is not a missing convenience.
    let msg = error_for(
        r#"
        struct P { x }
        fn main {
            let p = P { x: 1 }
            println(p.x)
        }
        "#,
    );
    assert!(
        msg.contains("Expected ':' and a type after field 'x'"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_can_hold_text() {
    // The refusal this file used to carry argued from a `(ptr, len)` pair, which
    // RFC 0009 deleted. A field is one slot and a string is one pointer, so what
    // is left to *show* is that the field prints the text it was given rather
    // than a number: the wrong import would print a pointer as an integer from a
    // module that validates, which is the failure a type check has to prevent.
    //
    // The integer and nested-array fields also prove that each value has its
    // own offset and that array pointers retain their recursive type in a record.
    let output = run(r#"
        struct Token { text: string, id: int, matrix: array<array<int>> }
        fn main {
            let t = Token { text: "hi", id: 7, matrix: [[1, 2], [3, 4]] }
            println(t.text)
            println(t.id)
            let matrix: array<array<int>> = t.matrix
            matrix[1][0] = 9
            println(matrix[1][0])
        }
        "#);

    assert_eq!(output, "hi\n7\n9\n");
}

#[test]
fn a_text_field_can_be_reassigned() {
    let output = run(r#"
        struct Token { text: string }
        fn main {
            let t = Token { text: "first" }
            println(t.text)
            t.text = "second"
            println(t.text)
        }
        "#);

    assert_eq!(output, "first\nsecond\n");
}

#[test]
fn a_text_field_holds_its_own_value_across_two_records() {
    // Two records, because one record's field reading back correctly says
    // nothing about whether the two allocations overlapped: the second `text`
    // would overwrite the first, and the print would still succeed.
    let output = run(r#"
        struct Token { text: string, id: int }
        fn main {
            let a = Token { text: "alpha", id: 1 }
            let b = Token { text: "beta", id: 2 }
            println(a.text)
            println(b.text)
            println(a.id + b.id)
        }
        "#);

    assert_eq!(output, "alpha\nbeta\n3\n");
}

#[test]
fn a_field_naming_an_undeclared_record_is_rejected() {
    let msg = error_for(
        r#"
        struct P { thing: Missing, many: array<Missing> }
        fn main { println(1) }
        "#,
    );
    assert!(
        msg.contains("unknown type 'Missing' in field 'P.thing'")
            && msg.contains("unknown type 'Missing' in field 'P.many'"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_parameter_naming_an_undeclared_record_is_rejected() {
    let msg = error_for(
        r#"
        fn f(p: Ghost) { println(1) }
        fn main { println(1) }
        "#,
    );
    assert!(
        msg.contains("unknown type 'Ghost' in parameter 'p' of 'f'"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_record_declared_twice_is_rejected() {
    let msg = error_for(
        r#"
        struct P { x: int }
        struct P { y: int }
        fn main { println(1) }
        "#,
    );
    assert!(
        msg.contains("record 'P' is declared more than once"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_field_declared_twice_in_one_record_is_rejected() {
    let msg = error_for(
        r#"
        struct P { x: int, x: int }
        fn main { println(1) }
        "#,
    );
    assert!(
        msg.contains("declares field 'x' more than once"),
        "unexpected message: {msg}"
    );
}

#[test]
fn an_unknown_primitive_is_still_an_unknown_type() {
    // The record change must not have made every unrecognised name a record.
    // `Void` is not a value type and `i64` is not a type name; both were rejected
    // before records existed and both still have to be.
    let msg = error_for("fn main { let x: i64 = 5 \n println(x) }");
    assert!(
        msg.contains("unknown type 'i64'") && msg.contains("expected one of int"),
        "unexpected message: {msg}"
    );

    let msg = error_for("fn main { let x: Void = 1 \n println(x) }");
    assert!(
        msg.contains("unknown type 'Void'"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_program_with_no_records_is_untouched() {
    // The feature adds no import and no instruction to a module that declares
    // nothing, so the behaviour of every existing program is preserved.
    //
    // The one shape change is deliberate, and it is later than records: every
    // module carries the exported `__alloc` now, so a host that returns a
    // string has one allocator to ask no matter what the program itself
    // allocates. Two cursors over one memory region is how host strings used
    // to be overwritten by the module heap (H1); a module that emitted no
    // allocator forced the host onto its own end-of-memory cursor, which is
    // exactly the uncoordinated placement. What must not appear either way is
    // a *host* allocation import.
    let wat = astrixa::pipeline::compile_to_wat("fn main { println(42) }", None).expect("compiles");
    assert!(
        wat.contains("(func $__alloc (export \"__alloc\")"),
        "every module should export the shared allocator, allocating or not:\n{wat}"
    );
    assert!(
        !wat.contains("host_alloc"),
        "allocation must not become a host import:\n{wat}"
    );
}

#[test]
fn a_record_module_carries_the_allocator() {
    // The counterpart: a record allocates, so the bump allocator has to be
    // emitted. It is the same one arrays use, not a second heap and not a host
    // import, which is why no runtime had to change.
    let wat = astrixa::pipeline::compile_to_wat(
        "struct P { x: int }\nfn main { let p = P { x: 1 } \n println(p.x) }",
        None,
    )
    .expect("compiles");
    assert!(
        wat.contains("call $__alloc"),
        "a record should be allocated from the existing heap:\n{wat}"
    );
    assert!(
        !wat.contains("host_alloc"),
        "allocation must not become a host import:\n{wat}"
    );
}

#[test]
fn a_field_offset_is_a_constant_in_the_generated_code() {
    // The offset is resolved from the declaration, so there is no name to look up
    // and nothing to search at run time. `r.c` is the third field, at byte 8.
    let wat = astrixa::pipeline::compile_to_wat(
        "struct R { a: int, b: int, c: int }\nfn main { let r = R { a: 1, b: 2, c: 3 } \n println(r.c) }",
        None,
    )
    .expect("compiles");
    assert!(
        wat.contains("i32.load offset=8"),
        "the third field should be a load at offset 8:\n{wat}"
    );
}

// A record with a field that is a record needs the outer address kept while the
// inner literal is built. That is the case where a stray value on the stack
// corrupts every following store, and it validates while doing it, so it is worth
// a test of its own rather than only as part of `a_record_can_hold_another_record`.
#[test]
fn building_a_record_around_another_leaves_nothing_on_the_stack() {
    let output = run(r#"
        struct A { v: int }
        struct B { first: A, second: int }
        fn main {
            let a = A { v: 4 }
            let b = B { first: a, second: 6 }
            println(b.first.v)
            println(b.second)
        }
        "#);
    assert_eq!(output, "4\n6\n");
}
