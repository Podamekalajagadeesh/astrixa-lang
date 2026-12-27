//! A builtin's arguments are checked, not only counted.
//!
//! `builtin_arity.rs` closed half of this: a builtin called with the wrong
//! *number* of arguments is an error. What the arguments were was still nobody's
//! business unless the builtin was `print`, `println` or `panic` — the three
//! whose host import is chosen from the argument's type, so the three where a
//! wrong type produced a module that failed validation rather than a wrong
//! answer.
//!
//! Measured before this file existed, on the compiler as it stood:
//!
//! ```text
//! abs(typo_variable)   compiled, reported success, emitted `local.get $typo_variable`
//! abs("x")             compiled, printed a number
//! sqrt("16")           compiled, printed a number
//! len(42)              compiled, read memory at address 42 and printed a length
//! sha256(42)           compiled, hashed memory at address 42
//! ai.generate(42)      compiled, asked the host for a model at address 42
//! ```
//!
//! The first is the one that matters most, because it is the promise
//! `undeclared_names.rs` already makes — *an undeclared name never produces a
//! module* — and a builtin call was the one position where it did not hold. The
//! rest are the shape this repository keeps refusing to ship: a program the
//! compiler calls correct, which computes something the program never asked for.
//!
//! The checks live in `stdlib::builtin_arg_kind`, next to `builtin_arity`,
//! because the registry has always known how many arguments a builtin takes and
//! never what they are.

use astrixa::pipeline::compile_to_wat;
use wasmparser::{Validator, WasmFeatures};

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

fn accepts(source: &str) {
    compile_to_wat(source, None).unwrap_or_else(|e| panic!("{e}\nfor:\n{source}"));
}

/// Compile, and require the module to be valid WebAssembly.
///
/// The same helper `undeclared_names.rs` uses, for the same reason: for
/// `abs(typo)` the old compiler produced a *module*, so "does it compile" is not
/// the assertion. What broke is that the compiler agreed its own output loaded.
fn compile_and_validate(source: &str) -> Result<(), String> {
    let wat = compile_to_wat(source, None).map_err(|e| e.to_string())?;
    let wasm = wat::parse_str(&wat).map_err(|e| e.to_string())?;
    Validator::new_with_features(WasmFeatures::all())
        .validate_all(&wasm)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[test]
fn an_undeclared_name_inside_a_builtin_call_is_reported() {
    // The name arrives in a position where nothing used to look: `abs` has no
    // signature, so there was no parameter to resolve it against and no code
    // that walked it at all.
    let msg = error_for("fn main {\n  let total = abs(typo_variable)\n  println(total)\n}\n");
    assert!(
        msg.contains("'typo_variable' is not declared"),
        "unexpected message: {msg}"
    );
}

#[test]
fn an_undeclared_name_inside_a_builtin_call_never_produces_a_module() {
    // The invariant, restated for the position that did not have it. This used
    // to hand back a module containing `local.get $typo_variable`.
    let result =
        compile_and_validate("fn main {\n  let total = abs(typo_variable)\n  println(total)\n}\n");
    assert!(
        result.is_err(),
        "a builtin's argument must be resolved before a module is emitted"
    );
}

#[test]
fn len_takes_text_or_an_array() {
    // Both readings are real and neither is a guess: text is counted to its
    // terminator, an array is read at its length word. What `len` cannot do is
    // take a number, because there is no length at address `n` that belongs to
    // the argument — the old behaviour read memory there and returned whatever
    // it found.
    let msg = error_for("fn main {\n  let n = len(42)\n  println(n)\n}\n");
    assert!(
        msg.contains("'len' expects text, bytes, or an array, got Int (argument 0)"),
        "unexpected message: {msg}"
    );

    accepts("fn main {\n  let n = len(\"abc\")\n  println(n)\n}\n");
    accepts("fn main {\n  let xs = [1, 2, 3]\n  let n = len(xs)\n  println(n)\n}\n");
}

#[test]
fn a_number_where_text_is_expected_is_refused() {
    // The bare spellings: a hash reads its argument as bytes, and an integer is
    // an address, not a message.
    let cases = [
        (
            "fn main {\n  let h = sha256(42)\n  println(h)\n}\n",
            "'sha256'",
        ),
        (
            "fn main {\n  let h = keccak(42)\n  println(h)\n}\n",
            "'keccak'",
        ),
        ("fn main {\n  let h = hash(42)\n  println(h)\n}\n", "'hash'"),
    ];
    for (source, name) in cases {
        let msg = error_for(source);
        assert!(
            msg.contains(&format!("{name} expects text, got Int (argument 0)")),
            "unexpected message for {name}: {msg}"
        );
    }
}

#[test]
fn text_where_a_number_is_expected_is_refused() {
    // The mirror image, and the same reason: the number is what the import
    // wants, and the module either fails validation or computes from a pointer
    // read as an integer.
    let cases = [
        (
            "fn main {\n  let a = abs(\"x\")\n  println(a)\n}\n",
            "'abs'",
        ),
        (
            "fn main {\n  let s = sqrt(\"16\")\n  println(s)\n}\n",
            "'sqrt'",
        ),
        (
            "fn main {\n  let m = max(1, \"a\")\n  println(m)\n}\n",
            "'max'",
        ),
        ("fn main {\n  exit(\"bye\")\n}\n", "'exit'"),
        ("fn main {\n  sleep(\"1000\")\n}\n", "'sleep'"),
    ];
    for (source, name) in cases {
        let msg = error_for(source);
        assert!(
            msg.contains(&format!("{name} expects an integer, got String (argument")),
            "unexpected message for {name}: {msg}"
        );
    }
}

#[test]
fn the_dotted_spelling_is_checked_as_well() {
    // `ai.*`, `fs.*` and `web3.*` arrive at a different arm: the import
    // resolver rewrites an imported call to its qualified name, so
    // `ai.classify(42)` is a `ModuleCall` and never reaches `ExprKind::Call`.
    // Checking one path and not the other would make the qualified spelling the
    // one that lets a number reach a model.
    let cases = [
        (
            "fn main {\n  let r = ai.generate(42)\n  println(r)\n}\n",
            "'ai.generate'",
        ),
        (
            "fn main {\n  let r = ai.classify(42)\n  println(r)\n}\n",
            "'ai.classify'",
        ),
        (
            "fn main {\n  let c = fs.read(42)\n  println(c)\n}\n",
            "'fs.read'",
        ),
        (
            "fn main {\n  let b = web3.balance(42)\n  println(b)\n}\n",
            "'web3.balance'",
        ),
        (
            "fn main {\n  let ok = string.contains(42, \"a\")\n  println(ok)\n}\n",
            "'string.contains'",
        ),
        (
            "fn main {\n  let ok = string.starts_with(42, \"a\")\n  println(ok)\n}\n",
            "'string.starts_with'",
        ),
        (
            "fn main {\n  let ok = string.ends_with(42, \"a\")\n  println(ok)\n}\n",
            "'string.ends_with'",
        ),
        (
            "fn main {\n  let t = string.trim(42)\n  println(t)\n}\n",
            "'string.trim'",
        ),
    ];
    for (source, name) in cases {
        let msg = error_for(source);
        assert!(
            msg.contains(&format!("{name} expects ")) && msg.contains("argument 0"),
            "unexpected message for {name}: {msg}"
        );
    }
}

#[test]
fn panic_keeps_the_wording_it_has_always_had() {
    // `panic` is a keyword parsed only as a statement, so the message it has
    // always produced is the only spelling there is, and the builtin's argument
    // check must not invent a second one for it.
    let msg = error_for("fn main {\n  panic(42)\n}\n");
    assert!(
        msg.contains("panic() requires a string message, got Int"),
        "unexpected message: {msg}"
    );
    assert!(!msg.contains("'panic' expects"), "second wording: {msg}");

    accepts("fn main {\n  panic(\"something went wrong\")\n}\n");
}

#[test]
fn the_accepted_arguments_still_compile() {
    // The other half of every check: what it refuses is measured against what it
    // must keep allowing. Each of these is a call that exists in `tests/`,
    // `examples/`, `stdlib/` or `docs/`.
    let programs = [
        "fn main {\n  println(42)\n}\n",
        "fn main {\n  println(\"text\")\n}\n",
        "fn main {\n  println(true)\n}\n",
        "fn main {\n  let a = abs(0 - 7)\n  println(a)\n}\n",
        "fn main {\n  println(pow(2, 10))\n}\n",
        "fn main {\n  println(min(3, 9))\n}\n",
        "fn main {\n  println(rand(100))\n}\n",
        "fn main {\n  let h = sha256(\"x\")\n  println(h)\n}\n",
        "fn main {\n  let r = ai.classify(\"routine payroll transfer\")\n  println(r)\n}\n",
        "fn main {\n  let b = web3.balance(\"0xabc\")\n  println(b)\n}\n",
        "fn main {\n  let xs = [1, 2]\n  println(len(xs))\n}\n",
        "fn main {\n  println(string.contains(\"abc\", \"b\"))\n}\n",
        "fn main {\n  println(string.starts_with(\"abc\", \"a\"))\n}\n",
        "fn main {\n  println(string.ends_with(\"abc\", \"c\"))\n}\n",
        "fn main {\n  println(string.trim(\"  abc  \"))\n}\n",
    ];
    for source in programs {
        accepts(source);
        assert!(
            compile_and_validate(source).is_ok(),
            "accepted program did not produce a loadable module:\n{source}"
        );
    }
}
