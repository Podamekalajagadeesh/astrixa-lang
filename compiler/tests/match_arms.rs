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
//! The second case — an arm whose body is *text* — was the same bug one step
//! further on, and RFC 0009 closed it: a literal is stored NUL-terminated, so it
//! leaves one value like every other expression. Both are asserted by running the
//! program, since the failure mode was a module that reported success and would
//! not load.

use wasmi::{Caller, Engine, Linker, Module, Store};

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

    // One pointer to NUL-terminated bytes, as every text import takes since
    // RFC 0009. This harness was the last place in the tree still expecting the
    // `(ptr, len)` pair, which is how a stale signature survived the change.
    linker
        .func_wrap(
            "env",
            "println_text",
            |mut c: Caller<'_, HostState>, ptr: i32| {
                let text = read_text(&c, ptr);
                c.data_mut().output.push_str(&text);
                c.data_mut().output.push('\n');
            },
        )
        .expect("println_text should register");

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

/// Read a NUL-terminated string out of the module's exported memory.
///
/// A scan to the terminator rather than a length, because that is the shape every
/// text import has taken since RFC 0009: a literal in the data section is stored
/// terminated, and a host builtin returns a pointer to a terminated buffer.
fn read_text(caller: &Caller<'_, HostState>, ptr: i32) -> String {
    let Some(wasmi::Extern::Memory(memory)) = caller.get_export("memory") else {
        panic!("module did not export its memory");
    };
    let bytes = memory.data(caller);
    let start = (ptr.max(0) as usize).min(bytes.len());
    let mut end = start;
    while end < bytes.len() && bytes[end] != 0 {
        end += 1;
    }
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

/// Compile `source` and return what the compiler said, for the checks that are
/// about a program that must *not* compile.
///
/// The position is part of the answer: a diagnostic about a pattern has to be
/// on the arm that wrote it, not on the `match` three lines up, so these tests
/// assert on the line as well as on the words.
fn error_of(source: &str) -> String {
    match astrixa::pipeline::compile_to_wat(source, None) {
        Ok(_) => panic!("expected a compile error, but it compiled:\n{source}"),
        Err(e) => e.to_string(),
    }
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
    // No arm leaves a value anyone reads, so each arm's zero is pushed rather
    // than the store finding an empty stack.
    //
    // The catch-all is there because a `match` covering only some of the values
    // is a compile error now — see `an_integer_match_without_a_catch_all_is_
    // rejected` below — so the arms end with one that matches everything, which
    // is also the arm the unwritten result slot used to be mistaken for.
    let output = run(r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                2 => println(2)
                _ => println(3)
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
fn a_text_arm_runs() {
    // This test used to assert that a text arm produced a module which *failed*
    // validation, and said so in a comment: "if this is now passing, the fix landed
    // and this test should be replaced with one asserting the module runs."
    //
    // The fix was RFC 0009. An arm body that is text left a `(ptr, len)` pair and
    // the result slot stored one of them, so the other was still on the stack at
    // the end of the branch. With a literal stored NUL-terminated it leaves one
    // value like everything else, and the question the old comment asked - "how
    // many values does an expression leave, and what should happen to the extras" -
    // has an answer for text: one.
    //
    // Asserted by running it, because the failure mode was a module that reported
    // success and would not load.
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
fn a_variable_pattern_binds_the_scrutinee() {
    // A variable pattern is a catch-all that also names what it caught, so the
    // arm body has something to read.
    //
    // The name was registered by the type checker and never given a slot by
    // lowering. The body emitted a `local.get` for a slot that did not exist,
    // which meant this built successfully and failed afterwards with "undefined
    // local variable `$n`" - an error naming a compiler-generated local, after a
    // build that had said the program was fine. Asserted by running it, because
    // that is where the failure was.
    let output = run(r#"
        fn main {
            println(match 5 {
                n => n + 1
            })
        }
        "#);
    assert_eq!(output, "6\n");

    // In the fall-through position, after literal arms that did not match. The
    // variable arm is the one taken, and it binds the same scrutinee the
    // comparisons above were against.
    let output = run(r#"
        fn main {
            let x = 7
            println(match x {
                1 => 10
                2 => 20
                n => n + 100
            })
        }
        "#);
    assert_eq!(output, "107\n");

    // The binding read directly, which is the shape that decides which host
    // import a `print` needs: `n` is the scrutinee, so its type is the
    // scrutinee's, and the integer import is the one that matches. Inferring it
    // as unknown chose the text import and printed whatever sat at the
    // integer's address — an empty line.
    let output = run(r#"
        fn main {
            match 5 {
                n => println(n)
            }
        }
        "#);
    assert_eq!(output, "5\n");

    // Both operands the binding, so neither side of the arithmetic is known
    // from anything else.
    let output = run(r#"
        fn main {
            let x = 3
            println(match x {
                n => n + n
            })
        }
        "#);
    assert_eq!(output, "6\n");
}

#[test]
fn a_variable_pattern_does_not_destroy_what_it_shadows() {
    // The other half of a variable pattern: the name it takes belongs to the
    // arm, and whatever the name meant outside the arm is still there after it.
    //
    // The checker registered the pattern's name, then deleted it after the arm
    // whatever it had overwritten. When the pattern shadowed a `let` of the
    // same name — which is the ordinary way to write "bind the thing I am
    // matching on" — the deletion removed the `let`, and the next use of the
    // name was reported as undeclared.
    let output = run(r#"
        fn main {
            let x = 1
            let y = match x {
                x => 9
            }
            println(y)
            println(x)
        }
        "#);
    assert_eq!(output, "9\n1\n");

    // Shadowing a name of a different type, so the restored binding is not
    // merely present but is the outer one's type — the pattern's name took the
    // scrutinee's, and leaving that in place would have chosen the text import
    // for an integer.
    let output = run(r#"
        fn main {
            let x = 42
            let s = "hi"
            let y = match s {
                x => 7
            }
            println(y)
            println(x)
        }
        "#);
    assert_eq!(output, "7\n42\n");
}

// ---------------------------------------------------------- binding scope

// The same pattern binding, looked at from after the arm. Everything above
// assumes the name is still usable or that what it shadowed comes back; both are
// about what the arm's body *produces*. This is about how long the name itself
// lives.
//
// It is the one binding in the language whose life is not the whole function.
// Lowering gives it a slot for the arm alone and takes the name back when the
// arm ends, while the checker keeps the name in its symbol table — because
// lowering reads that table later to type a call made *inside* the arm, and
// deleting the name is what once made `match 5 { n => println(n) }` choose the
// text import for an integer. The two therefore disagree the moment the arm is
// over: a use after the `match` is a live local to the checker and a name with
// no slot to lowering, so it reaches codegen as `local.get $v` for a local
// nothing declared. The compiler reported success and every WebAssembly
// assembler rejected the module.
//
// So the name stays in the table for lowering's benefit and is refused at its
// own line instead. Assigning to one is here too: lowering looked the name up in
// a table the arm's exit had already emptied and emitted no store at all, so the
// assignment was accepted and then dropped.

#[test]
fn a_pattern_binding_is_refused_after_its_match() {
    // The smallest shape of it: the binding is read one line past the `}` that
    // ended the arm it was made in.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            let y = match x {
                0 => 0
                v => v + 1
            }
            println(y)
            println(v)
        }
        "#,
    );

    assert!(
        error.contains("only in scope inside that arm"),
        "a binding that outlived its arm should say so, got: {error}"
    );
    assert!(
        error.contains("bound by a match pattern on line 6"),
        "the error should name the pattern that bound it, got: {error}"
    );
    assert!(
        error.contains("line 9, column"),
        "the error should be reported on the line that used it, got: {error}"
    );
    assert!(
        error.contains("bind the value with `let` after the match"),
        "the error should say what to write instead, got: {error}"
    );
}

#[test]
fn a_pattern_binding_in_a_nested_match_is_refused_after_that_match() {
    // Two of them, one per `match`: the inner arm's name is out of scope as soon
    // as the inner `match` ends — still inside the outer arm, where the outer
    // binding is perfectly fine to use.
    let error = error_of(
        r#"
        fn main {
            let a = 7
            let y = match a {
                0 => 0
                p => match a {
                    0 => 1
                    q => q + p
                }
            }
            println(y)
            println(q)
        }
        "#,
    );

    assert!(
        error.contains("'q' is bound by a match pattern"),
        "the inner binding should be the one refused, got: {error}"
    );
    assert!(
        error.contains("line 12, column"),
        "the error should be on the line that read `q`, got: {error}"
    );
}

#[test]
fn a_pattern_binding_after_a_statement_position_match_is_refused() {
    // Not only a value-position `match`: a statement one binds the same way and
    // retires the name the same way.
    let error = error_of(
        r#"
        fn main {
            let a = 1
            match a {
                1 => println(1)
                v => println(v)
            }
            println(v)
        }
        "#,
    );

    assert!(
        error.contains("only in scope inside that arm"),
        "a statement-position match should retire its binding too, got: {error}"
    );
}

#[test]
fn a_binding_of_the_same_name_used_after_two_matches_is_refused() {
    // The case that tells a real outer binding from a retired one. The second
    // arm rebinds `v`, so there are two retirements of the same name and one
    // read after both; answering "was something already in the table?" would
    // have called the first retirement an outer binding and let the read past.
    let error = error_of(
        r#"
        fn main {
            let a = 2
            let b = match a {
                1 => 1
                v => v
            }
            let c = match a {
                1 => 1
                v => v * 10
            }
            println(b)
            println(c)
            println(v)
        }
        "#,
    );

    assert!(
        error.contains("only in scope inside that arm"),
        "two matches binding one name should not make it usable after either, got: {error}"
    );
    assert!(
        error.contains("bound by a match pattern on line 10"),
        "the error should name the second pattern, the one that retired the name, got: {error}"
    );
    assert!(
        error.contains("line 14, column"),
        "the error should be on the line that read `v`, got: {error}"
    );
}

#[test]
fn assigning_to_a_pattern_binding_after_its_match_is_refused() {
    // Without a read, this compiled, assembled, and did nothing: the store was
    // never emitted, because lowering's table had no entry for the name. An
    // assignment accepted and then dropped is a silent wrong program, which is
    // worse than the assembler refusing one.
    let error = error_of(
        r#"
        fn main {
            let a = 1
            let y = match a { v => v }
            v = 5
        }
        "#,
    );

    assert!(
        error.contains("only in scope inside that arm"),
        "an assignment to a retired binding should be refused, got: {error}"
    );
    assert!(
        !error.contains("variable 'v' not defined"),
        "it should not be reported as never having existed, got: {error}"
    );
}

#[test]
fn a_pattern_binding_shadowing_an_outer_local_still_reads_after_the_match() {
    // The other direction, and the reason a use is not simply refused when the
    // name was in the table before: this one *did* belong to the function, the
    // arm took it for the duration of the arm, and what it shadowed is restored
    // when the arm ends. Reads after the `match` are the outer binding.
    let output = run(r#"
        fn main {
            let v = 100
            let x = 1
            let y = match x {
                0 => 0
                v => v + 1
            }
            println(y)
            println(v)
        }
        "#);
    assert_eq!(output, "2\n100\n");
}

#[test]
fn a_pattern_binding_is_usable_inside_its_arm() {
    // The whole point of binding one, and the half that used to work: the name
    // is in scope for the arm's body, including when that body is another
    // `match` that goes on to bind its own name from the outer arm's.
    let output = run(r#"
        fn main {
            let a = 7
            let y = match a {
                0 => 0
                p => match a {
                    0 => 1
                    p2 => p2 + p
                }
            }
            println(y)
        }
        "#);
    assert_eq!(output, "14\n");
}

#[test]
fn a_let_after_a_match_binding_of_the_same_name_is_a_new_binding() {
    // A `let` is how a name outlives a `match`. It redeclares, so it must reach
    // its own reads as the new binding rather than be refused for the arm that
    // used to own the name.
    let output = run(r#"
        fn main {
            let a = 1
            let y = match a { v => v }
            let v = 7
            println(v)
            println(y)
        }
        "#);
    assert_eq!(output, "7\n1\n");
}

#[test]
fn a_pattern_binding_is_not_visible_to_a_later_function() {
    // Per function, like every other name here. In another function the
    // retirement is not recorded at all, so what it says is the ordinary answer:
    // no such name.
    let error = error_of(
        r#"
        fn main {
            let a = 1
            let y = match a { n => n }
            println(y)
        }
        fn other {
            println(n)
        }
        "#,
    );

    assert!(
        error.contains("'n' is not declared"),
        "a later function should report an undeclared name, not a scope error from another one, got: {error}"
    );
    assert!(
        !error.contains("only in scope inside that arm"),
        "the retirement should not cross a function boundary, got: {error}"
    );
}

// --------------------------------------- patterns, exhaustiveness, dead arms

// Everything above is about what an arm's body leaves behind. These are about
// whether the arms can match at all: a pattern of the wrong type, the same
// pattern twice, an arm after one that matches everything, and a `match` whose
// arms cover only some of the values.
//
// That last one is the reason this section exists. A `match` whose arms never
// match leaves the result slot unwritten, which is a zero — so `match x { 1 =>
// 10 }` prints 10 for 1 and 0 for everything else, from a program that compiled
// and said nothing. There is no warning mechanism in the compiler to say it
// softly, and a zero arriving where a value was expected is not a soft problem.

#[test]
fn a_boolean_match_is_exhaustive_when_both_values_are_covered() {
    // A Bool is the one open-ended-free type here: two values, both of which can
    // be written as patterns, so a match over one needs no catch-all. Asserted
    // by running both halves, because a checker that accepted the match and
    // lowered only one arm would still pass a compile-only test.
    let output = run(r#"
        fn main {
            let b = true
            println(match b {
                true => 10
                false => 20
            })
            let c = false
            println(match c {
                true => 10
                false => 20
            })
        }
        "#);
    assert_eq!(output, "10\n20\n");
}

#[test]
fn a_boolean_match_that_covers_one_value_is_rejected() {
    // The other half of the rule, and the shape that used to compile: one of the
    // two Booleans listed, nothing to catch the other, and a zero where the
    // missing arm's value should have been.
    let error = error_of(
        r#"
        fn main {
            let b = true
            let v = match b {
                true => 10
            }
            println(v)
        }
        "#,
    );

    assert!(
        error.contains("not exhaustive"),
        "a Bool match missing a case should be reported as non-exhaustive, got: {error}"
    );
    assert!(
        error.contains("covers true"),
        "the message should say which case is missing, got: {error}"
    );

    // The same with `false` covered and `true` left out, so a fix that only
    // ever looked for one of the two would show up.
    let error = error_of(
        r#"
        fn main {
            let b = false
            let v = match b {
                false => 10
            }
            println(v)
        }
        "#,
    );

    assert!(
        error.contains("covers false"),
        "the message should name the case that is covered, got: {error}"
    );
}

#[test]
fn an_integer_match_without_a_catch_all_is_rejected() {
    // Integers are open-ended: no list of them is complete, so the only sound
    // answer is an arm that matches everything. This is the program that used
    // to print 1 for `x = 1` and 0 for every other value, in a match that had
    // been accepted.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                2 => println(2)
            }
        }
        "#,
    );

    assert!(
        error.contains("not exhaustive"),
        "an integer match with no catch-all should be reported, got: {error}"
    );
    assert!(
        error.contains("open-ended"),
        "the message should say why no list of integers is complete, got: {error}"
    );

    // The same for text, which is open-ended for the same reason. Strings can
    // be written as patterns, and two of them are still not all of them.
    let error = error_of(
        r#"
        fn main {
            let s = "hi"
            match s {
                "hi" => println(1)
                "bye" => println(2)
            }
        }
        "#,
    );

    assert!(
        error.contains("not exhaustive"),
        "a string match with no catch-all should be reported, got: {error}"
    );
}

#[test]
fn a_variable_arm_satisfies_the_exhaustiveness_rule() {
    // A name is a catch-all that also binds, so it settles the question the
    // same way `_` does — and it is the arm that takes the value the literal
    // arms above it missed. Both halves are run: the first arm, and the one
    // that binds.
    let output = run(r#"
        fn main {
            let x = 1
            println(match x {
                1 => 10
                n => n + 100
            })
            let y = 7
            println(match y {
                1 => 10
                n => n + 100
            })
        }
        "#);
    assert_eq!(output, "10\n107\n");

    // And on a Bool, where the rule it satisfies is the one that would
    // otherwise need both literals written out.
    let output = run(r#"
        fn main {
            let b = false
            println(match b {
                true => 10
                other => 20
            })
        }
        "#);
    assert_eq!(output, "20\n");
}

#[test]
fn a_literal_pattern_of_the_wrong_type_is_rejected() {
    // A pattern has to be able to match what is being matched against. `true`
    // against an integer is an arm that can never be taken — the comparison is
    // against 1 — and saying so at compile time is the whole point, because
    // nothing at run time would.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                true => println(1)
                _ => println(2)
            }
        }
        "#,
    );

    assert!(
        error.contains("can never match"),
        "a Bool pattern on an integer should be rejected, got: {error}"
    );
    assert!(
        error.contains("Bool") && error.contains("Int"),
        "the message should name both types, got: {error}"
    );
    assert!(
        error.contains("line 5"),
        "the position should be the arm that wrote the pattern, got: {error}"
    );

    // The other direction: an integer pattern on a Bool.
    let error = error_of(
        r#"
        fn main {
            let b = true
            match b {
                1 => println(1)
                _ => println(2)
            }
        }
        "#,
    );

    assert!(
        error.contains("can never match") && error.contains("Int") && error.contains("Bool"),
        "an Int pattern on a Bool should be rejected, got: {error}"
    );

    // And text against an integer, which is the third pairing the parser can
    // produce.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                "hi" => println(1)
                _ => println(2)
            }
        }
        "#,
    );

    assert!(
        error.contains("can never match") && error.contains("String"),
        "a String pattern on an integer should be rejected, got: {error}"
    );

    // A Float scrutinee against an integer pattern. The parser has no float
    // pattern, so every literal pattern against a Float is one of these, and
    // the arm would compare an integer against the bits of a float.
    let error = error_of(
        r#"
        fn main {
            let f = 1.5
            match f {
                1 => println(1)
                _ => println(2)
            }
        }
        "#,
    );

    assert!(
        error.contains("can never match") && error.contains("Float"),
        "an Int pattern on a Float should be rejected, got: {error}"
    );
}

#[test]
fn a_duplicate_literal_pattern_is_rejected() {
    // The second arm cannot be taken whatever the value is: the first one has
    // already matched it. Nothing at run time says so — the comparison is
    // emitted, evaluated, and lost — so this is a compile-time error.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                1 => println(2)
                _ => println(3)
            }
        }
        "#,
    );

    assert!(
        error.contains("same as the one on line 5"),
        "a repeated pattern should name the arm it repeats, got: {error}"
    );
    assert!(
        error.contains("line 6"),
        "the position should be the arm that repeats it, got: {error}"
    );

    // Two identical strings, so the check is not only about integers.
    let error = error_of(
        r#"
        fn main {
            let s = "hi"
            match s {
                "hi" => println(1)
                "hi" => println(2)
                other => println(3)
            }
        }
        "#,
    );

    assert!(
        error.contains("same as the one on line 5"),
        "a repeated string pattern should be reported, got: {error}"
    );

    // `1` and `"1"` are two different patterns, not a duplicate: one of them is
    // also a type error against an integer scrutinee, and neither mistake is
    // the other.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                "1" => println(2)
                _ => println(3)
            }
        }
        "#,
    );

    assert!(
        !error.contains("same as the one on line"),
        "`1` and `\"1\"` are not duplicates, got: {error}"
    );
}

#[test]
fn an_arm_after_a_wildcard_is_rejected() {
    // Lowering stops at the first arm that matches everything, so every arm
    // after one is code that is emitted for nobody. It used to be accepted, and
    // the arm simply never ran — the worst place for a typo to hide.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                _ => println(2)
                3 => println(3)
            }
        }
        "#,
    );

    assert!(
        error.contains("can never run"),
        "an arm after `_` should be rejected, got: {error}"
    );
    assert!(
        error.contains("line 6"),
        "the message should say where the catch-all was written, got: {error}"
    );
    assert!(
        error.contains("line 7"),
        "the position should be the arm that can never run, got: {error}"
    );
}

#[test]
fn an_arm_after_a_variable_catch_all_is_rejected() {
    // The same catch-all, one that also binds. The name does not make the arms
    // after it any more reachable than `_` does.
    let error = error_of(
        r#"
        fn main {
            let x = 1
            match x {
                1 => println(1)
                n => println(n)
                3 => println(3)
            }
        }
        "#,
    );

    assert!(
        error.contains("can never run"),
        "an arm after a variable catch-all should be rejected, got: {error}"
    );
    assert!(
        error.contains("`n` on line 6"),
        "the message should name the binding that caught everything, got: {error}"
    );
}
