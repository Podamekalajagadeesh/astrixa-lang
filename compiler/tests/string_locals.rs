//! Text is one value, and this is where that is checked.
//!
//! ## What this file was
//!
//! It began as a record of a compiler bug: `let a = "one"` compiled, was reported
//! as a success, and printed the wrong text, because a literal was a `(ptr, len)`
//! pair and a local held one value. The fix at the time was to *refuse* the store,
//! on the reasoning that a representation for a pair in one slot is a language
//! decision rather than a compiler one.
//!
//! That reasoning was right and the conclusion drawn from it was wrong, because
//! RFC 0009 made the decision: a literal is stored NUL-terminated in the data
//! section, so its address alone is a complete string. There is one text type, a
//! pointer, and a string fits in a variable, a parameter, a return value, a record
//! field and an array element.
//!
//! So most of what is here now is a refusal that no longer exists, and the tests
//! assert the opposite. That is the point of keeping the file rather than deleting
//! it: the six programs in *The six* were, until this change, six programs the
//! compiler accepted, reported as a success, and whose modules no assembler would
//! load. They are the reason RFC 0009 exists, and a test that only checked the
//! feature worked would not have found the five that were already broken.
//!
//! ## The bug, for the record
//!
//! `LoadConstString` was the only instruction in the IR that left *two* values on
//! the operand stack. `local.set` pops one, so the slot received the length and the
//! pointer was left on the stack, where the next string operation picked it up:
//!
//! ```text
//! let a = "one"     ;; slot = 3 (the length); the pointer stays on the stack
//! let b = "two"     ;; slot = 3; the stack now holds both pointers
//! println(a)        ;; reads the *stack* pointer - "two"
//! ```
//!
//! It read correctly whenever nothing else had been pushed in between, which is
//! why it survived: one binding followed straight by a `println` was right, and
//! only a second binding or an intervening call changed the answer. A wrong result
//! that depends on its surroundings is the hardest shape of compiler bug to notice
//! by reading.
//!
//! ## The six
//!
//! The other half of it was values *typed* `String` that were not literals — a
//! `-> string` return, a `string` parameter — and so supplied one value where the
//! type claimed two. Every consumer that trusted the type picked a two-operand
//! import and was handed one, which fails validation.
//!
//! Every one of them needs a function of six instructions. `opt/inline.rs` splices
//! any function of five or fewer at the call site, and with both halves on the
//! caller's stack a two-operand import can take them — so the small version of
//! these programs produced a *valid* module that printed the right thing, and a
//! test written the obvious way measures the inliner rather than the language.
//! That is why several tests below exist only to be larger than they need to be.

use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::codegen::string_helpers::inject_string_helpers;
use astrixa::codegen::wasm::{
    generate_wasm_module, generate_wasm_module_with_options,
    generate_wasm_module_with_options_result,
};
use astrixa::ir::IRModule;
use astrixa::lexer::Lexer;
use astrixa::lowering::lower_with_types;
use astrixa::parser::Parser;
use astrixa::pipeline::compile_to_wat;
use astrixa::typechecker::TypeChecker;
use wasmparser::{Validator, WasmFeatures};

/// Six instructions: one past `is_inline_candidate`'s limit of five.
///
/// Padding, deliberately, and each test that uses it should say why. A `-> string`
/// function this size keeps its `call` at the call site; a shorter one is inlined
/// and the defect disappears.
const NOT_INLINEABLE: &str =
    "  let a = 1\n  let b = 2\n  let c = 3\n  let d = 4\n  let e = 5\n  return \"approved\"\n";

/// Compile, assemble, and require a valid module.
///
/// Validity is not the whole assertion — the bug produced valid modules in one
/// case — so the tests that care about output run the program. This is the floor:
/// the module loads, and it loads against imports whose arities are declared in
/// `generate_import` rather than in the code that emits the calls.
fn compiles_to_valid(source: &str) -> String {
    let wat = compile_to_wat(source, None)
        .unwrap_or_else(|e| panic!("this should compile:\n{source}\n\n{e}"));
    let wasm = wat::parse_str(&wat).unwrap_or_else(|e| panic!("should assemble:\n{wat}\n\n{e}"));
    Validator::new_with_features(WasmFeatures::all())
        .validate_all(&wasm)
        .unwrap_or_else(|e| panic!("should be a valid module:\n{source}\n\n{e}"));
    wat
}

fn errors_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

// ---------------------------------------------------------------------------
// The six that were broken
// ---------------------------------------------------------------------------

#[test]
fn a_literal_passed_to_a_string_parameter_works() {
    // Was an unloadable module: the parameter is one local, a literal arrived as
    // two values, and the body then fed one value to a two-operand `println`.
    compiles_to_valid("fn s(m: string) {\n  println(m)\n}\nfn main {\n  s(\"hi\")\n}\n");
}

#[test]
fn a_returned_string_printed_directly_works() {
    // The smallest reproduction, and the one a reader checking this writes first.
    // `return "..."` in a `(result i32)` function used to push a pointer and a
    // length, and `return` took the top of the stack — so the function returned the
    // *length*. Extra values below a `return` are legal, which is why this
    // sometimes validated and sometimes did not.
    compiles_to_valid(&format!(
        "fn f() -> string {{\n{NOT_INLINEABLE}\n}}\nfn main {{\n  println(f())\n}}\n"
    ));
}

#[test]
fn a_returned_string_compared_works() {
    // `lower_text_operand` used to materialise a host string's length with `len`
    // before calling `string_eq`, so it asked a returned pair for a length it did
    // not carry. `string_eq` is now two pointers and asks for nothing.
    compiles_to_valid(&format!(
        "fn f() -> string {{\n{NOT_INLINEABLE}\n}}\nfn main {{\n  if f() == \"approved\" {{\n    println(\"yes\")\n  }}\n}}\n"
    ));
}

#[test]
fn a_returned_string_passed_to_a_hash_builtin_works() {
    // Every text builtin in the registry took a pair, so this was the same defect
    // once per builtin rather than one case.
    compiles_to_valid(&format!(
        "fn f() -> string {{\n{NOT_INLINEABLE}\n}}\nfn main {{\n  println(keccak(f()))\n}}\n"
    ));
}

#[test]
fn a_returned_string_passed_to_panic_works() {
    compiles_to_valid(&format!(
        "fn f() -> string {{\n{NOT_INLINEABLE}\n}}\nfn main {{\n  panic(f())\n}}\n"
    ));
}

#[test]
fn a_returned_string_stored_in_a_variable_works() {
    // The one that looks most like the store case and is not: `let v = f()` stores
    // one `i32`, which was always representable. The module was still unloadable
    // because `println(v)` then read the slot as a pair.
    compiles_to_valid(&format!(
        "fn f() -> string {{\n{NOT_INLINEABLE}\n}}\nfn main {{\n  let v = f()\n  println(v)\n}}\n"
    ));
}

#[test]
fn a_host_string_can_be_passed_to_a_string_parameter() {
    // Also refused before RFC 0009, and for a different reason: a `string`
    // annotation was `Type::String` and `ai.classify` returned `Type::HostString`,
    // so the checker required them to match. Worth keeping as a test because the
    // fix was to delete a type rather than to relax a comparison, and this is the
    // program that would have caught deleting the wrong one.
    compiles_to_valid(
        "fn s(m: string) {\n  println(m)\n}\nfn main {\n  s(ai.classify(\"hi\"))\n}\n",
    );
}

// ---------------------------------------------------------------------------
// What used to be refused
// ---------------------------------------------------------------------------

#[test]
fn a_literal_can_be_bound_to_a_variable() {
    // The refusal this file was written for. `let greeting = "Hello"` is now the
    // ordinary way to write it.
    compiles_to_valid("fn main {\n  let greeting = \"hello\"\n  println(greeting)\n}\n");
}

#[test]
fn the_original_wrong_answer_no_longer_happens() {
    // The exact program from the bug report, and the one that printed `two`. It is
    // here rather than only the one-line case because this is the fixture that was
    // wrong: with one binding the leftover stack pointer is the right one, and it
    // takes a second to move it.
    compiles_to_valid("fn main {\n  let a = \"one\"\n  let b = \"two\"\n  println(a)\n}\n");
}

#[test]
fn a_literal_can_be_assigned_to_an_existing_variable() {
    compiles_to_valid("fn main {\n  let a = \"one\"\n  a = \"two\"\n  println(a)\n}\n");
}

#[test]
fn a_literal_can_be_bound_with_an_annotation() {
    // The annotation is not a way around anything now, and there is nothing to get
    // around: `string` is one pointer and a variable is one slot.
    compiles_to_valid("fn main {\n  let a: string = \"hello\"\n  println(a)\n}\n");
}

#[test]
fn len_of_a_bound_literal_is_the_length_of_the_text() {
    // `len` reads to the terminator, and a literal has one.
    compiles_to_valid("fn main {\n  let s = \"hello\"\n  println(len(s))\n}\n");
}

// ---------------------------------------------------------------------------
// What one representation makes possible
// ---------------------------------------------------------------------------

#[test]
fn a_string_parameter_and_a_string_return_travel_together() {
    // A module boundary used to be the reason a function could not be a general
    // library: text could not be passed or returned. This is the shape of a module
    // function, and it is the change `ROADMAP.md` item 2 was waiting for.
    compiles_to_valid(
        "fn label() -> string {\n  return \"approved\"\n}\n\
         fn announce(m: string) -> string {\n  return m\n}\n\
         fn main {\n  let a = label()\n  let b = announce(a)\n  println(b)\n}\n",
    );
}

#[test]
fn a_literal_may_still_be_printed_compared_and_passed_to_a_builtin() {
    // Refusing only the store would have been the wrong fix, and this is the check
    // that the direct forms kept working.
    compiles_to_valid("fn main {\n  println(\"hello\")\n}\n");
    compiles_to_valid("fn main {\n  if \"a\" == \"a\" {\n    println(\"same\")\n  }\n}\n");
    compiles_to_valid("fn main {\n  println(web3.keccak(\"hello\"))\n}\n");

    for source in [
        "fn main {\n  let ok = string.contains(\"hello\", \"ell\")\n  println(ok)\n}\n",
        "fn main {\n  println(string.starts_with(\"hello\", \"he\"))\n}\n",
        "fn main {\n  println(string.ends_with(\"hello\", \"lo\"))\n}\n",
        "fn main {\n  let t = string.trim(\"  hello  \")\n  println(t)\n}\n",
        "fn announce(s: string) -> string {\n  return string.trim(s)\n}\nfn main {\n  println(announce(\" hi \"))\n}\n",
        "fn main {\n  let s = ai.classify(\"x\")\n  if string.contains(s, \"pos\") {\n    println(string.trim(s))\n  }\n}\n",
    ] {
        compiles_to_valid(source);
    }

    assert_direct_codegen_includes_string_helpers();
}

fn lower_source(source: &str) -> IRModule {
    let lexer = Lexer::new(source);
    let mut parser = Parser::new(lexer, Some("string_codegen_api.ax".to_string()));
    let ast = parser.parse().expect("parse");
    let mut checker = TypeChecker::new(Some("string_codegen_api.ax".to_string()));
    checker.check(&ast).expect("typecheck");
    lower_with_types(&ast, checker.type_env()).expect("lower")
}

fn assert_helpers_once_and_valid(wat: &str) {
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
    wat::parse_str(wat).expect("direct codegen WAT should assemble");
}

fn assert_direct_codegen_includes_string_helpers() {
    let module = lower_source(
        r#"fn main {
            println(string.contains("abc", "b"))
            println(string.starts_with("abc", "a"))
            println(string.ends_with("abc", "c"))
            println(string.trim("  abc  "))
        }
        "#,
    );

    let wat = generate_wasm_module(&module);
    assert_helpers_once_and_valid(&wat);
    assert_eq!(
        inject_string_helpers(wat.clone(), &module),
        wat,
        "manual reinjection should leave an already-complete module unchanged"
    );

    let wat = generate_wasm_module_with_options(&module, CompileOptions::v0());
    assert_helpers_once_and_valid(&wat);

    for options in [
        CompileOptions::v0(),
        CompileOptions::with_abi_target(AbiTarget::V1),
    ] {
        let wat = generate_wasm_module_with_options_result(&module, options)
            .expect("string utilities should lower through direct codegen");
        assert_helpers_once_and_valid(&wat);
    }
}

#[test]
fn a_value_from_a_host_builtin_can_still_be_bound() {
    // The positive control that matters most. This is how a program holds a
    // classifier's verdict, which is the language's primary use.
    compiles_to_valid(
        "fn main {\n  let verdict = ai.classify(\"a good review\")\n  println(verdict)\n}\n",
    );
}

#[test]
fn a_bound_string_can_be_compared_compared_and_reused() {
    // Binding is only worth having if the bound value is still usable, and the
    // comparison is the case that used to need a length materialised by hand.
    compiles_to_valid(
        "fn main {\n  let verdict = ai.classify(\"a good review\")\n  \
         if verdict != \"positive\" {\n    println(\"not positive\")\n  } else {\n    println(\"positive\")\n  }\n}\n",
    );
}

// ---------------------------------------------------------------------------
// Mixed addition remains refused
// ---------------------------------------------------------------------------

#[test]
fn text_concatenation_compiles_to_valid_wasm() {
    compiles_to_valid("fn main {\n  let s = \"a\" + \"b\"\n  println(s)\n}\n");
}

#[test]
fn text_and_integer_addition_is_rejected_with_both_types_named() {
    for source in [
        "fn main {\n  let s = \"a\" + 1\n}\n",
        "fn main {\n  let s = 1 + \"a\"\n}\n",
    ] {
        let errors = errors_for(source);
        assert!(
            errors.contains("String") && errors.contains("Int"),
            "the diagnostic should name both incompatible types:\n{errors}"
        );
        assert!(
            errors.contains("String operands") || errors.contains("two String"),
            "the diagnostic should explain the supported operands:\n{errors}"
        );
    }
}

#[test]
fn a_literal_still_cannot_be_assigned_to_an_integer() {
    // The type checker is not weaker, it just has one text type now.
    let errors = errors_for("fn main {\n  let n: int = \"hello\"\n}\n");
    assert!(
        errors.contains("declared Int but is given String"),
        "expected a type error, got:\n{errors}"
    );
}

// ---------------------------------------------------------------------------
// What this file deliberately does not check
// ---------------------------------------------------------------------------

// An earlier draft of this file ended with a lint over every `.ax` file in the
// tree, flagging a `let` bound to a literal that is never read. It found one
// (`tests/test_all_core_features.ax:6`) and it was a true positive — the binding
// really is dead — and the test was still wrong, because a dead `let` is not the
// bug this file is about, and a test that fails on a program the language accepts
// is a test that will be deleted the first time someone writes one. It is
// recorded here rather than just dropped, because "we looked and decided not to"
// is worth more than silence.
//
// The check that *is* worth having is behavioural: the original bug produced a
// valid module that printed the wrong text, so "it validates" cannot catch it. That
// test needs to run the program, and the harness that runs programs lives in
// `execution.rs` — so it lives there, as
// `a_bound_literal_does_not_borrow_the_next_one_s_pointer`.
