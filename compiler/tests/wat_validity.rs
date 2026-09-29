//! WebAssembly validity oracle.
//!
//! The other integration tests assert that generated WAT *contains* certain
//! substrings. That is satisfied by string literals appearing in comments, so
//! it cannot distinguish a valid module from garbage.
//!
//! These tests instead run each program through the real pipeline
//! (lexer -> parser -> typechecker -> lowering -> optimizer -> codegen) and
//! assert the result is a *valid* WebAssembly module. A wrong branch depth, an
//! unbalanced operand stack, or a call to an undefined function all fail here.
//!
//! Note: `wat::parse_str` only encodes text to binary; it does not validate.
//! Validation requires `wasmparser::Validator`, which is what actually checks
//! label depths and operand stack types.

use astrixa::pipeline::compile_to_wat;
use wasmparser::{Validator, WasmFeatures};

/// Compile ASTRIXA source all the way to WAT, panicking with a useful message
/// if any stage rejects the input.
fn compile(source: &str) -> String {
    compile_to_wat(source, None)
        .unwrap_or_else(|e| panic!("compilation failed: {e}\n--- source ---\n{source}"))
}

/// The oracle: the WAT must encode to a module that passes full WebAssembly
/// validation.
#[track_caller]
fn assert_valid(source: &str) {
    let wat = compile(source);
    validate_wat("<inline>", &wat);
}

/// Validate an already-generated module, labelling failures with `label`.
#[track_caller]
fn validate_wat(label: &str, wat: &str) {
    let wasm = wat::parse_str(wat).unwrap_or_else(|e| {
        panic!("[{label}] WAT failed to encode: {e}\n--- generated wat ---\n{wat}")
    });

    if let Err(err) = Validator::new_with_features(WasmFeatures::all()).validate_all(&wasm) {
        panic!("[{label}] generated WAT is invalid: {err}\n--- generated wat ---\n{wat}");
    }
}

#[test]
fn arithmetic_produces_valid_module() {
    assert_valid(
        r#"
        fn add(a, b) {
            return a + b
        }
        fn main {
            let x = add(20, 22)
        }
        "#,
    );
}

#[test]
fn string_print_produces_valid_module() {
    assert_valid(
        r#"
        fn main {
            print("hello astrixa")
        }
        "#,
    );
}

#[test]
fn early_return_produces_valid_module() {
    assert_valid(
        r#"
        fn classify(n) {
            if n == 1 {
                return 90
            }
            return 40
        }
        fn main {
            let score = classify(1)
        }
        "#,
    );
}

#[test]
fn if_else_produces_valid_module() {
    assert_valid(
        r#"
        fn main {
            let approved = true
            if approved {
                print("Decision: APPROVE")
            } else {
                print("Decision: REJECT")
            }
        }
        "#,
    );
}

#[test]
fn while_loop_produces_valid_module() {
    assert_valid(
        r#"
        fn main {
            let i = 0
            while i < 10 {
                i = i + 1
            }
        }
        "#,
    );
}

#[test]
fn nested_if_inside_while_produces_valid_module() {
    assert_valid(
        r#"
        fn main {
            let i = 0
            while i < 10 {
                if i == 5 {
                    print("five")
                }
                i = i + 1
            }
        }
        "#,
    );
}

#[test]
fn multiple_functions_with_strings_produce_valid_module() {
    // Regression guard: the data section and the per-function string
    // allocator must agree on offsets, otherwise this module would decode
    // garbage even though it validates.
    assert_valid(
        r#"
        fn greet {
            print("first function body")
        }
        fn farewell {
            print("second function body")
        }
        fn main {
            greet()
            farewell()
        }
        "#,
    );
}

/// Every example the compiler accepts must produce a module that validates.
///
/// Examples that fail to compile are reported as skipped rather than silently
/// ignored, so that a newly broken example is visible in the test output.
/// The examples the compiler cannot compile yet, with the reason.
///
/// These examples each want a piece of syntax or a type the language does not
/// have yet. The reasons below are the *current* ones, re-checked against the
/// compiler rather than carried over: typed parameters are implemented, so an
/// example blocked on those has moved on to something else.
///
/// They are listed rather than silently skipped: an unlisted example that fails
/// to compile fails this test, so a broken example cannot be added unnoticed. An
/// entry should be deleted from this list as soon as its example compiles, and
/// that deletion is the point at which the example becomes covered.
const KNOWN_UNCOMPILABLE_EXAMPLES: &[(&str, &str)] = &[
    (
        "contract_with_ai_advanced.ax",
        "reads `msg.sender` and assigns into a `state` map by string key; \
         `a.b` is module access, so a field on an object is not a syntax",
    ),
    (
        "defi_portfolio_demo.ax",
        "imports `ai-tools`, which no module provides",
    ),
    (
        "package_usage_example.ax",
        "calls `factorial`, which no module defines. It also `print`s with several \
         arguments at once, which used to be a second, quieter problem rather than \
         an error: the call took the two most recent operands, left the string's \
         pointer and length shifted by one, and produced a valid module that \
         printed the wrong thing. A builtin's argument count is checked now",
    ),
    (
        "smart_contract_token.ax",
        "declares `u256` parameters, which has no 32-bit representation",
    ),
    (
        "wallet_contract.ax",
        "reads `msg.sender`, where `a.b` is module access rather than a field",
    ),
    // Both example packages, `examples/math-package/src/index.ax` and
    // `examples/ai-tools-package/src/index.ax`. Keyed by file name, so one
    // entry covers both because the test matches on `file_name()`.
    //
    //
    // Repairing them is a bigger job than deleting the annotations.
    // `math-package` is not listed any more. RFC 0008 gave the language a return
    // annotation, and the annotation was the only thing wrong with it.
    //
    // The reason it was ever listed is kept above, because that incident is why
    // the parser now requires a body: the parser used to read the parameters,
    // find `->` where it expected `{`, and fall back to an empty body, with the
    // unconsumed `->` and the whole block after it skipped as unrecognised
    // top-level tokens. Every such function compiled to `i32.const 0; return` -
    // twelve of them in `math-package` - which validated, exported, and returned
    // zero for every argument.
    //
    // That is also why `function_body.rs` checks the *contents* of a body's
    // instructions rather than only that the module validates: validity cannot
    // tell a working function from one that returns zero.
    //
    // This file is the remaining one. It concatenates strings with `+`, which
    // compiles to a module that prints the wrong thing.
    (
        "index.ax",
        "concatenates strings with `+`, which the language does not implement",
    ),
];

#[test]
fn all_compilable_examples_produce_valid_modules() {
    use std::collections::HashSet;

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
    let mut checked = 0usize;
    // Which allowlist entries were actually hit, keyed by the 'static name so
    // it can be compared against the list afterwards.
    let mut still_broken: HashSet<&'static str> = HashSet::new();
    let mut regressions: Vec<String> = Vec::new();

    // Recursive, so that moving an example into `examples/wip/` does not take it
    // out of the check. The allowlist is most useful for the files that are known
    // not to work: it is what makes "we know this one is broken" a checked
    // statement rather than a shrug. Scanning one directory only would make the
    // quarantine a way to stop looking.
    fn collect_examples(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                collect_examples(&path, out);
            } else if path.extension().map(|e| e == "ax").unwrap_or(false) {
                out.push(path);
            }
        }
    }

    let mut entries = Vec::new();
    collect_examples(&dir, &mut entries);
    entries.sort();

    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let source = std::fs::read_to_string(&path).expect("example should be readable");

        // The path, not just the file name: `import` resolves relative to the
        // file being compiled, so handing over a bare name would leave the
        // resolver with only the working directory to go on. `main.ax` imports
        // `math`, and it lives in the repository's stdlib.
        match compile_to_wat(&source, path.to_str()) {
            Ok(wat) => {
                validate_wat(&name, &wat);
                checked += 1;
            }
            Err(e) => match KNOWN_UNCOMPILABLE_EXAMPLES.iter().find(|(n, _)| *n == name) {
                Some((listed, _)) => {
                    still_broken.insert(listed);
                }
                None => regressions.push(format!("{name}: {e}")),
            },
        }
    }

    assert!(
        checked > 0,
        "no example compiled, so this test proved nothing"
    );

    // An example that starts compiling should leave the list, so a stale entry
    // is reported rather than tolerated: it means the example is now covered
    // and the comment justifying its absence is out of date.
    for (name, reason) in KNOWN_UNCOMPILABLE_EXAMPLES {
        assert!(
            still_broken.contains(name),
            "[{name}] is listed as uncompilable ({reason}) but it now compiles; \
             remove it from KNOWN_UNCOMPILABLE_EXAMPLES so it is validated"
        );
    }

    assert!(
        regressions.is_empty(),
        "these examples do not compile and are not listed in \
         KNOWN_UNCOMPILABLE_EXAMPLES:\n  {}",
        regressions.join("\n  ")
    );
}
