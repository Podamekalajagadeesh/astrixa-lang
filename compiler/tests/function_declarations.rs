//! A top-level function name has to be unique, and it cannot be a builtin the
//! program also calls.
//!
//! The type checker gives a declared function precedence over a builtin of the
//! same name and checks it against its own signature. Lowering does the
//! opposite: every call whose name is a registered builtin goes to the host
//! import, without consulting the declaration. One program, two answers.
//!
//! What that produces depends on the builtin, and neither half is good. Most
//! builtins reach Wasm as host imports named after themselves — `len`, `abs`,
//! `min`, `max`, `pow`, `rand`, `time`, `input`, `exit`, `hash`, `sha256`,
//! `sleep` — so the module both defines `$len` and imports `$len`, and no
//! assembler accepts the result. `print` and `println` reach the host as
//! `print_int`/`print_text`, so the module assembles, runs, and silently does
//! something other than what was written: this used to compile
//!
//! ```text
//! fn print(a, b) { println(a + b) }
//! fn main { print(1, 2) }
//! ```
//!
//! and print `2`.
//!
//! A declaration that is never called is none of this. It is dead code that
//! validates, and `examples/math-package` is one — `export fn abs/max/min`,
//! none of them called — so the rule is on the call, not on the name.
//!
//! Two declarations with one name is the simpler half: the checker registered
//! whichever it saw last, the first body was still walked, and a call resolved
//! against a signature that might not be the one the caller meant. There was no
//! diagnostic at all.

use astrixa::pipeline::compile_to_wat;

fn error_for(source: &str) -> String {
    compile_to_wat(source, None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("this should not compile:\n{source}"))
}

/// Compile, require success, and require the module to validate as WebAssembly.
///
/// The same oracle `wat_validity.rs` uses, in miniature. The programs in this
/// file that are accepted are accepted precisely because they do *not* collide,
/// so "the assembler is happy" is the claim worth making.
fn accepts_and_validates(source: &str) {
    let wat =
        compile_to_wat(source, None).unwrap_or_else(|e| panic!("{e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat)
        .unwrap_or_else(|e| panic!("WAT failed to encode: {e}\n--- generated wat ---\n{wat}"));
    if let Err(err) = wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
    {
        panic!("generated WAT is invalid: {err}\n--- generated wat ---\n{wat}");
    }
}

#[test]
fn two_functions_with_one_name_are_rejected() {
    let msg = error_for(
        "fn f() -> int { return 1 }\nfn f() -> int { return 2 }\nfn main() -> int { return f() }\n",
    );
    assert!(
        msg.contains("function 'f' is declared more than once"),
        "unexpected message: {msg}"
    );
}

#[test]
fn the_duplicate_says_where_the_first_declaration_is() {
    // The second declaration is what is reported, because that is the line a
    // reader has to change. The first line travels in the help.
    let msg = error_for(
        "fn f() -> int { return 1 }\nfn f() -> int { return 2 }\nfn main() -> int { return f() }\n",
    );
    assert!(
        msg.contains("the first declaration is on line 1"),
        "the help should name the first line: {msg}"
    );
}

#[test]
fn two_mains_are_rejected() {
    // `main` is not special. Two of it is two functions with one name.
    let msg = error_for("fn main() {}\nfn main() {}\n");
    assert!(
        msg.contains("function 'main' is declared more than once"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_builtin_name_called_from_the_program_is_rejected() {
    // The headline case. `len` is a builtin; a declaration of it is dead code
    // and the call reaches the host import instead.
    let msg = error_for(
        "fn len(a: int, b: int) -> int {\n  return a + b\n}\nfn main() -> int {\n  return len(3, 4)\n}\n",
    );
    assert!(
        msg.contains("'len' collides with a builtin of the same name"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_call_reached_through_a_comparison_still_counts() {
    // The obvious traversal misses the comparison operators: they are binary
    // forms like `Add` and nothing in the shape says "call". A call inside one
    // is still a call.
    let msg = error_for(
        "fn abs(a) {\n  return a\n}\nfn main() -> int {\n  if abs(0 - 3) == 3 {\n    return 1\n  }\n  return 0\n}\n",
    );
    assert!(
        msg.contains("'abs' collides with a builtin of the same name"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_call_reached_through_a_match_arm_still_counts() {
    let msg = error_for(
        "fn min(a, b) {\n  return a\n}\nfn main() -> int {\n  let x = match min(1, 2) {\n    1 => 0\n    _ => 1\n  }\n  return x\n}\n",
    );
    assert!(
        msg.contains("'min' collides with a builtin of the same name"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_call_reached_through_a_for_loop_still_counts() {
    // `for` desugars into a `Block` of statements, which is a statement form
    // rather than an expression form.
    let msg = error_for(
        "fn max(a, b) {\n  return a\n}\nfn main() -> int {\n  for i in 0..2 {\n    println(max(i, 1))\n  }\n  return 0\n}\n",
    );
    assert!(
        msg.contains("'max' collides with a builtin of the same name"),
        "unexpected message: {msg}"
    );
}

#[test]
fn a_builtin_name_declared_but_never_called_is_accepted() {
    // `examples/math-package` is exactly this: `export fn abs/max/min`, none of
    // them called, and a module that validates. When the file is imported the
    // calls it would receive arrive qualified — `mod.abs` — which is a different
    // name.
    let wat = compile_to_wat("export fn abs(a) {\n  return a\n}\nfn main() {}\n", None)
        .expect("a declaration with no call to it should compile");
    assert!(
        wat.contains("(func $abs"),
        "the declaration should still be emitted: {wat}"
    );
}

#[test]
fn distinct_names_and_legitimate_builtin_calls_are_accepted() {
    // The accepted half, in one program: a function whose name is free, and
    // builtins called as builtins.
    accepts_and_validates(
        r#"
        fn add(a, b) -> int {
            return a + b
        }
        fn main() -> int {
            println(len("hi"))
            println(abs(0 - 7))
            println(add(1, 2))
            return 0
        }
        "#,
    );
}

#[test]
fn a_module_may_export_a_function_whose_bare_name_is_a_builtin() {
    // `geometry.abs` and `abs` are different names, and the exporting file is never
    // asked to call itself bare: the loader rewrites the declaration to the
    // qualified form and the importing program calls it there. What the module
    // may not do is call its own `abs` unqualified, which is the rule above.
    let dir = std::env::temp_dir().join("astrixa_function_declarations_export");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("stdlib")).expect("create the project");
    std::fs::write(
        dir.join("stdlib").join("geometry.ax"),
        "export fn abs(a) {\n  return a\n}\n",
    )
    .expect("write the module");

    let source =
        "import geometry\nfn main() -> int {\n  println(geometry.abs(0 - 7))\n  return 0\n}\n";
    let (wat, _) =
        astrixa::pipeline::compile_to_wat_with_search_paths(source, None, &[dir.join("stdlib")])
            .unwrap_or_else(|e| panic!("{e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat).unwrap_or_else(|e| panic!("WAT failed to encode: {e}\n{wat}"));
    if let Err(err) = wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
    {
        panic!("generated WAT is invalid: {err}\n--- generated wat ---\n{wat}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
