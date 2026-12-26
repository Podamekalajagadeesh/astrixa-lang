//! Unary minus, and comparisons on two booleans.
//!
//! Both were missing in a way that is easy to miss: `abs(-42)` is a syntax error
//! and `flag == false` is a type error, so a program doing either of the most
//! ordinary things in arithmetic does not compile. Neither is a new capability —
//! `-` and `==` are documented operators, and the language was rejecting the
//! forms they take in two positions a person writes constantly.
//!
//! The evidence is in `tests/`. Four of the nine programs `compiler/tests/corpus.rs`
//! recorded as uncompilable were blocked on exactly these, and that corpus is
//! where this was found rather than a bug report: `test_step47_math.ax` needs
//! `abs(-42)`, `min(-5, 5)` and `max(-5, 5)`, and `test_booleans.ax` needs one
//! line, `if f == false`.
//!
//! See RFC 0005.

use astrixa::pipeline::compile_to_wat;
use wasmi::{Caller, Engine, Linker, Module, Store};

#[derive(Default)]
struct HostState {
    output: String,
}

/// Compile, instantiate and run `main`, returning everything printed.
///
/// Only `println_int` and `print_int` are registered: nothing in this file
/// needs a host string, and a test that reached for one would fail with "unknown
/// import" rather than quietly pass.
fn run(source: &str) -> String {
    let wat = compile_to_wat(source, None)
        .unwrap_or_else(|e| panic!("compilation failed: {e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat)
        .unwrap_or_else(|e| panic!("generated WAT did not encode: {e}\n--- wat ---\n{wat}"));

    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should compile");

    let mut store = Store::new(&engine, HostState::default());
    let mut linker = <Linker<HostState>>::new(&engine);
    for name in ["println_int", "print_int"] {
        linker
            .func_wrap("env", name, move |mut c: Caller<'_, HostState>, v: i32| {
                c.data_mut().output.push_str(&v.to_string());
                if name == "println_int" {
                    c.data_mut().output.push('\n');
                }
            })
            .unwrap_or_else(|e| panic!("{name} should register: {e}"));
    }

    // The four arithmetic builtins the corpus program uses, implemented the way
    // `runtime/run.js` implements them: `abs` and `min`/`max` as integers, and
    // `sqrt` truncated. Written out rather than looped because they have different
    // arities, and a match over arity has to return two different closure types.
    linker
        .func_wrap("env", "abs", |v: i32| v.abs())
        .expect("abs should register");
    linker
        .func_wrap("env", "min", |a: i32, b: i32| a.min(b))
        .expect("min should register");
    linker
        .func_wrap("env", "max", |a: i32, b: i32| a.max(b))
        .expect("max should register");
    linker
        .func_wrap("env", "sqrt", |v: i32| (v as f64).sqrt() as i32)
        .expect("sqrt should register");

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

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

fn accepts(source: &str) {
    compile_to_wat(source, None).unwrap_or_else(|e| panic!("{e}\n--- source ---\n{source}"));
}

#[test]
fn a_negative_literal_is_a_unary_minus_applied_to_a_positive_one() {
    // The lexer rejects a leading `-` on a number, so `-42` is this applied to
    // `42` rather than a constant of its own. Which is the right decomposition,
    // and it is what makes a negated literal and a negated variable the same
    // expression rather than two features that can drift.
    let output = run(r#"
        fn main {
            println(-42)
            let x = 7
            println(-x)
        }
        "#);
    assert_eq!(output, "-42\n-7\n");
}

#[test]
fn a_unary_minus_binds_tighter_than_any_binary_operator() {
    // Every case is signed the wrong way, so a swapped precedence shows up in the
    // answer rather than hiding. `-a * b` is -12, not -(a*b) = -12 — the same
    // here by accident, so `-a + b` is the one that distinguishes: `-(3+4)` would
    // be -7 and `(-3)+4` is 1.
    let output = run(r#"
        fn main {
            let a = 3
            let b = 4
            println(-a * b)
            println(a * -b)
            println(-a * -b)
            println(-a + b)
            println(a - -b)
        }
        "#);
    assert_eq!(output, "-12\n-12\n12\n1\n7\n");
}

#[test]
fn a_minus_after_a_binary_operator_is_allowed() {
    // The case that needs `unary` to recurse on itself. Without that, the right
    // operand of a binary operator has no way to begin with a minus, so `a - -b`
    // is a syntax error — which is the usual reason implementations leave unary
    // minus out, and it makes the feature look absent rather than incomplete.
    let output = run(r#"
        fn main {
            let a = 3
            let b = 4
            println(a - -b)
            println(--a)
        }
        "#);
    assert_eq!(output, "7\n3\n");
}

#[test]
fn a_negative_value_survives_a_function_boundary() {
    // Through a parameter and back through a return, so negation is checked on a
    // value rather than a constant. A lowering that dropped the sign would be
    // indistinguishable from a correct one on a literal.
    let output = run(r#"
        fn negate(x) {
            return -x
        }
        fn distance(a, b) {
            return a - b
        }
        fn main {
            println(negate(5))
            println(negate(-5))
            println(distance(3, 10))
            println(distance(3, -10))
        }
        "#);
    assert_eq!(output, "-5\n5\n-7\n13\n");
}

#[test]
fn a_negative_number_reaches_a_builtin_the_way_a_program_expects() {
    // The three calls `tests/test_step47_math.ax` was blocked on. Asserted
    // through the builtin rather than on a literal, because that is the shape the
    // corpus program has.
    let output = run(r#"
        fn main {
            println(abs(-42))
            println(min(-5, 5))
            println(max(-5, 5))
            println(sqrt(-0))
        }
        "#);
    assert_eq!(output, "42\n-5\n5\n0\n");
}

#[test]
fn negation_is_refused_on_anything_that_is_not_an_integer() {
    // A record is the case worth naming. Its value is one `i32` on the stack and
    // that `i32` is an *address*, so negating one would silently negate a
    // pointer — the worst reading an operator whose job is arithmetic can have.
    //
    // The record itself, not a field of it: `-p.a` reads an integer and negates
    // it, which is fine and is deliberately not what is rejected here.
    let record = error_for(
        r#"
        struct Point { a: int }
        fn main {
            let p = Point { a: 1 }
            println(-p)
        }
        "#,
    );
    assert!(
        record.contains("'-' expects an Int, got Point"),
        "unexpected message: {record}"
    );
    assert!(
        record.contains("negating one would negate the pointer"),
        "the message should say why: {record}"
    );

    for (fixture, label) in [
        ("let s = \"text\"\n  println(-s)", "String"),
        ("let b = true\n  println(-b)", "Bool"),
        ("let x: float = 1.5\n  println(-x)", "Float"),
    ] {
        let source = format!("fn main {{\n  {fixture}\n}}\n");
        let message = error_for(&source);
        assert!(
            message.contains(&format!("'-' expects an Int, got {label}")),
            "expected a rejection naming {label}, got: {message}"
        );
    }
}

#[test]
fn a_record_field_can_be_negated_because_it_is_an_integer() {
    // The counterpart to the refusal above, and the case a reader is most likely
    // to hit: `p.a` is a field read and its type is `Int`, so negating it is
    // ordinary arithmetic on an ordinary value. Only the record as a whole is a
    // pointer.
    let output = run(r#"
        struct Point { a: int, b: int }
        fn main {
            let p = Point { a: 5, b: 2 }
            println(-p.a)
            println(-p.b)
        }
        "#);
    assert_eq!(output, "-5\n-2\n");
}

#[test]
fn two_booleans_can_be_compared() {
    // `if f == false` was a type error, and it is one line of
    // `tests/test_booleans.ax`. No representation work: a `true` is already
    // `i32.const 1`, so this is the `i32.eq` the compiler emits for integers.
    let output = run(r#"
        fn main {
            let t = true
            let f = false
            println(t == true)
            println(t == false)
            println(f == false)
            println(t != false)
            println(f != false)
        }
        "#);
    assert_eq!(output, "1\n0\n1\n1\n0\n");
}

#[test]
fn address_and_bytes32_values_support_equality_and_inequality() {
    for fixture in [
        "let a: address = 1\n  let b: address = 2",
        "let a: bytes32 = 1\n  let b: bytes32 = 2",
    ] {
        accepts(&format!(
            "fn main {{\n  {fixture}\n  if a == b {{ println(1) }}\n  if a != b {{ println(2) }}\n}}\n"
        ));
    }
}

#[test]
fn a_boolean_comparison_works_in_a_condition() {
    // The shape the corpus program uses, which is the one that was blocked.
    let output = run(r#"
        fn main {
            let t = true
            let f = false
            if t {
                println(1)
            }
            if f == false {
                println(2)
            }
        }
        "#);
    assert_eq!(output, "1\n2\n");
}

#[test]
fn a_comparison_of_two_records_is_still_refused() {
    // A record value is an address, so `p == q` would answer "is this the same
    // block" while a reader takes it for "do these have equal fields". It
    // compiles to something and means something narrower than it looks like,
    // which is how a silent truncation of a balance became a bug worth a release.
    let message = error_for(
        r#"
        struct P { a: int }
        fn main {
            let p = P { a: 1 }
            let q = P { a: 1 }
            println(p == q)
        }
        "#,
    );
    assert!(
        message.contains(
            "'==' requires compatible Int, Bool, Address, Bytes32, U64, U256, or text operands, got P and P"
        ),
        "unexpected message: {message}"
    );
}

#[test]
fn a_mixed_comparison_is_still_refused() {
    // Adding the boolean case must not have loosened the rule in general: an
    // integer and a boolean are two different types, and a text and an integer
    // were refused before this and still are.
    for (fixture, label) in [
        (
            "let a = 1\n  let b = true\n  println(a == b)",
            "Int and Bool",
        ),
        ("let a = \"s\"\n  println(a == 1)", "String and Int"),
        ("let a: address = 1\n  println(a == 1)", "Address and Int"),
        ("let a: bytes32 = 1\n  println(a == 1)", "Bytes32 and Int"),
        (
            "let a: bytes32 = 1\n  let b = \"s\"\n  println(a == b)",
            "Bytes32 and String",
        ),
    ] {
        let source = format!("fn main {{\n  {fixture}\n}}\n");
        let message = error_for(&source);
        assert!(
            message.contains(
                "'==' requires compatible Int, Bool, Address, Bytes32, U64, U256, or text operands"
            ),
            "expected a rejection, got: {message}"
        );
        assert!(
            message.contains(label),
            "the message should name the operands, {label}: {message}"
        );
    }
}

#[test]
fn the_existing_comparisons_are_unaffected() {
    // The counterpart to every rejection above, so none of them can be satisfied
    // by refusing comparisons.
    accepts("fn main { println(1 == 1) \n println(1 != 2) \n println(1 < 2) }");
    accepts("fn main { println(\"a\" == \"a\") \n println(\"a\" != \"b\") }");
    accepts("fn main { let x = 5 \n if x > 3 { println(1) } }");
}

#[test]
fn a_negation_lowers_to_a_subtraction_from_zero() {
    // Not a dedicated instruction. `i32.sub` is the same speed as a negate and
    // the zero costs one `i32.const`, so a separate `Negate` would be an IR
    // variant, a codegen case and a test in exchange for nothing — there is no
    // optimiser here to recover the difference. Asserted on the emitted WAT so
    // the choice is recorded rather than accidental.
    // A variable, not a literal. The optimiser folds `0 - 1` into a single
    // `i32.const -1`, which is better than what is emitted here and would make
    // this assertion fail for a reason that has nothing to do with the lowering.
    // Both are asserted below.
    let wat = compile_to_wat("fn main { let x = 1\n println(-x) }", None).expect("compiles");
    assert!(
        wat.contains("i32.sub"),
        "a negation should lower to a subtraction from zero:\n{wat}"
    );

    let folded = compile_to_wat("fn main { println(-1) }", None).expect("compiles");
    assert!(
        folded.contains("i32.const -1"),
        "and a negated literal should fold into one constant:\n{folded}"
    );
    // Scoped to `main`, not the whole module: every module carries the shared
    // heap allocator now, and its memory-growth arithmetic contains an
    // `i32.sub` of its own that has nothing to do with negation lowering.
    let main_body = &folded[folded.find("(func $main").unwrap_or(0)..];
    assert!(
        !main_body.contains("i32.sub"),
        "leaving no subtraction behind:\n{main_body}"
    );
}

#[test]
fn a_negated_value_printed_uses_the_one_value_import() {
    // `infer_type_in` answers what type an expression has so lowering can pick
    // between the one-value `println_int` and the two-value `println_str`. It
    // had no arm for a negation, so the answer was `Unknown`, which lowering
    // reads as "might be text" — and `println(-5)` produced a module that failed
    // validation with one value on the stack.
    let wat = compile_to_wat("fn main { println(-5) }", None).expect("compiles");
    assert!(
        wat.contains("println_int"),
        "a negated integer is an integer:\n{wat}"
    );
    assert!(
        !wat.contains("println_str"),
        "and must not reach the two-value text import:\n{wat}"
    );
}

#[test]
fn division_prints_through_the_integer_import() {
    // The same question `a_negated_value_printed_uses_the_one_value_import` asks
    // of a negation, asked of a division: `check_expr` always knew `a / b` was
    // an `Int`, and `infer_type_in` had no arm for it, so the answer lowering
    // got was `Unknown` — which it reads as "might be text".
    //
    // This harness registers only the integer print imports, so a module that
    // reached for the text one fails at instantiation with an unknown import
    // rather than printing an empty line.
    let output = run(r#"
        fn main {
            let a = 10
            let b = 2
            println(a / b)
        }
        "#);
    assert_eq!(output, "5\n");
}

#[test]
fn a_match_printed_as_a_number_uses_the_integer_import() {
    // `infer_type_in` had no arm for `match` either, for the same reason and
    // with the same result. The arm bodies decide.
    let output = run(r#"
        fn main {
            let x = 2
            println(match x {
                1 => 10
                _ => 20
            })
        }
        "#);
    assert_eq!(output, "20\n");
}
