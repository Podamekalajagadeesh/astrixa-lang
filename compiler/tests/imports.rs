//! `import` resolution, end to end.
//!
//! The machinery these tests cover had never run. `import` parsed, and a
//! `ModuleLoader` existed, and nothing connected them: the statement was dropped
//! during lowering and a call to a module function was a name the type checker
//! rejected. So `import` in any program was either ignored or an error, and 6 of
//! the 12 files in `examples/` failed to compile because of it.
//!
//! Every test here writes a real module file and runs the resulting module, so a
//! regression shows up as a wrong number rather than as a compile error nobody
//! reads.

use std::path::{Path, PathBuf};

use astrixa::pipeline::compile_to_wat_with_search_paths;

/// A throwaway directory, so a test can put a module somewhere of its own and
/// nothing leaks between tests or into the repository.
struct Project {
    dir: PathBuf,
}

impl Project {
    fn new(name: &str) -> Project {
        let dir = std::env::temp_dir().join(format!("astrixa_import_{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("stdlib")).expect("create the project");
        Project { dir }
    }

    /// Write a module into the project's `stdlib/`.
    ///
    /// Returns nothing rather than `&Self` so a caller can write
    /// `let project = Project::new(..); project.module(..);` without a borrow
    /// of a temporary.
    fn module(&self, name: &str, source: &str) {
        std::fs::write(self.dir.join("stdlib").join(format!("{name}.ax")), source)
            .expect("write the module");
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What a run produced: everything the program printed, and whether `main`
/// returned or trapped.
///
/// The trap is recorded rather than raised inside the runner because `panic` is
/// the one construct here that is *meant* to stop the module: the host records
/// the message, and the instruction after the call is `unreachable`. Every other
/// test wants the trap to be a failure, and says so by going through [`run`].
struct RunOutcome {
    output: String,
    /// `Some(how)` when `main` did not return normally.
    trapped: Option<String>,
}

/// Run a program in `wasmi` with the standard host functions, and report what it
/// printed and how it ended. Integer printing is all these tests need; the
/// module functions are integer-valued.
fn run_outcome(project: &Project, source: &str) -> RunOutcome {
    use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

    let file = project.path().join("app.ax");
    std::fs::write(&file, source).expect("write the program");

    let (wat, _imported) =
        compile_to_wat_with_search_paths(source, file.to_str(), &[project.path().join("stdlib")])
            .unwrap_or_else(|e| panic!("compilation failed: {e}\n--- source ---\n{source}"));

    let wasm = wat::parse_str(&wat)
        .unwrap_or_else(|e| panic!("generated WAT is not valid: {e}\n--- wat ---\n{wat}"));

    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should compile");

    #[derive(Default)]
    struct HostState {
        output: String,
    }

    let mut store = Store::new(&engine, HostState::default());
    let mut linker = <Linker<HostState>>::new(&engine);

    fn memory_of(caller: &Caller<'_, HostState>) -> wasmi::Memory {
        match caller.get_export("memory") {
            Some(Extern::Memory(m)) => m,
            _ => panic!("the module did not export its memory"),
        }
    }

    /// The NUL-terminated string at `ptr`, which is the shape text arrives in
    /// since RFC 0009: one pointer, with the end found by scanning rather than
    /// passed alongside it.
    fn c_string(caller: &Caller<'_, HostState>, ptr: i32) -> String {
        let memory = memory_of(caller);
        let bytes = memory.data(caller);
        let start = (ptr as usize).min(bytes.len());
        let mut end = start;
        while end < bytes.len() && bytes[end] != 0 {
            end += 1;
        }
        String::from_utf8_lossy(&bytes[start..end]).into_owned()
    }

    linker
        .func_wrap(
            "env",
            "print_int",
            |mut caller: Caller<'_, HostState>, value: i32| {
                caller.data_mut().output.push_str(&value.to_string());
            },
        )
        .expect("print_int import");

    linker
        .func_wrap(
            "env",
            "println_int",
            |mut caller: Caller<'_, HostState>, value: i32| {
                caller.data_mut().output.push_str(&value.to_string());
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_int import");

    linker
        .func_wrap(
            "env",
            "print_text",
            |mut caller: Caller<'_, HostState>, ptr: i32| {
                let text = c_string(&caller, ptr);
                caller.data_mut().output.push_str(&text);
            },
        )
        .expect("print_text import");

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
        .expect("println_text import");

    // `panic` is an ordinary host import taking one pointer, so a program that
    // reaches one needs it resolved or the module will not instantiate at all.
    // It records the message and returns rather than trapping, so that a test
    // can assert on the text that was built — which is the half that matters
    // when the message is an expression rather than a literal. Every other test
    // here simply never imports it.
    linker
        .func_wrap(
            "env",
            "panic",
            |mut caller: Caller<'_, HostState>, ptr: i32| {
                let text = c_string(&caller, ptr);
                caller.data_mut().output.push_str(&text);
                caller.data_mut().output.push('\n');
            },
        )
        .expect("panic import");

    // These tests check program behavior, not gas accounting.
    linker
        .func_wrap("env", "gas_charge", |_amount: i32| {})
        .expect("gas_charge import");

    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate against the provided imports");

    // `main` is generated as `(result i32)`, so that is the signature to call it
    // through; `()` would not match the module's own type.
    let main = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("the module should export main");
    let trapped = match main.call(&mut store, ()) {
        Ok(_) => None,
        Err(e) => Some(format!("{e}")),
    };

    RunOutcome {
        output: store.data().output.clone(),
        trapped,
    }
}

/// Run a program that is expected to finish, and return what it printed.
fn run(project: &Project, source: &str) -> String {
    match run_outcome(project, source) {
        RunOutcome {
            output,
            trapped: None,
        } => output,
        RunOutcome {
            output,
            trapped: Some(reason),
        } => panic!("main should run, but it trapped ({reason}); it had printed:\n{output}"),
    }
}

/// Run a program that is expected to reach `panic`, and return what it printed
/// on the way there. Fails if the program returns instead, so the assertion on
/// the message cannot pass by accident.
fn run_until_panic(project: &Project, source: &str) -> String {
    match run_outcome(project, source) {
        RunOutcome {
            output,
            trapped: Some(_),
        } => output,
        RunOutcome {
            output,
            trapped: None,
        } => panic!("the program should have panicked, but main returned; it printed:\n{output}"),
    }
}

fn error_of(source: &str) -> String {
    match astrixa::pipeline::compile_to_wat(source, None) {
        Ok(_) => panic!("expected a compile error, but it compiled:\n{source}"),
        Err(e) => e.to_string(),
    }
}

/// As [`error_of`], but with a project's `stdlib/` on the search path, so a test
/// can compile a program that imports a module it wrote.
fn error_in(project: &Project, source: &str) -> String {
    let file = project.path().join("app.ax");
    std::fs::write(&file, source).expect("write the program");

    match compile_to_wat_with_search_paths(source, file.to_str(), &[project.path().join("stdlib")])
    {
        Ok(_) => panic!("expected a compile error, but it compiled:\n{source}"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn an_imported_function_runs_and_math_clamp_obeys_bounds() {
    let project = Project::new("basic");
    project.module(
        "risk",
        "export fn penalise(base, penalty) {\n  if base > penalty {\n    return base - penalty\n  }\n  return 0\n}\n",
    );

    let output = run(
        &project,
        "import risk\nimport risk\n\nfn main {\n  println(risk.penalise(90, 30))\n}\n",
    );

    assert_eq!(output, "60\n");

    let project = Project::new("stdlib_math_clamp");
    project.module("math", include_str!("../../stdlib/math.ax"));

    let output = run(
        &project,
        "import math\n\nfn main {\n  println(math.clamp(-5, 0, 10))\n  println(math.clamp(0, 0, 10))\n  println(math.clamp(5, 0, 10))\n  println(math.clamp(10, 0, 10))\n  println(math.clamp(15, 0, 10))\n  println(math.clamp(8, 7, 7))\n}\n",
    );
    assert_eq!(output, "0\n0\n5\n10\n10\n7\n");

    let output = run_until_panic(
        &project,
        "import math\n\nfn main {\n  println(math.clamp(1, 10, 0))\n}\n",
    );
    assert_eq!(output, "math.clamp: lower bound exceeds upper bound\n");
}

#[test]
fn both_branches_of_an_imported_function_are_reachable() {
    // A module function that always returned one value would satisfy a
    // transcript-based test while being wrong half the time.
    let project = Project::new("branches");
    project.module(
        "risk",
        "export fn penalise(base, penalty) {\n  if base > penalty {\n    return base - penalty\n  }\n  return 0\n}\n",
    );

    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(risk.penalise(90, 30))\n  println(risk.penalise(10, 30))\n}\n",
    );

    assert_eq!(output, "60\n0\n", "the floor branch must be reachable");
}

#[test]
fn a_module_function_can_call_another_one_in_the_same_module() {
    let project = Project::new("internal");
    project.module(
        "risk",
        "fn floor(n) {\n  if n > 0 {\n    return n\n  }\n  return 0\n}\n\nexport fn safe(base, penalty) {\n  return floor(base - penalty)\n}\n",
    );

    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(risk.safe(90, 30))\n  println(risk.safe(10, 30))\n}\n",
    );

    assert_eq!(output, "60\n0\n");
}

#[test]
fn a_module_can_import_another_module() {
    let project = Project::new("nested");
    project.module(
        "base",
        "export fn clamp(n) {\n  if n > 10 {\n    return 10\n  }\n  return n\n}\n",
    );
    project.module(
        "bridge",
        "import base\n\nexport fn lower(n) {\n  return clamp(n)\n}\n",
    );
    project.module(
        "risk",
        "import bridge\n\nexport fn apply(n) {\n  return lower(n)\n}\n\nexport fn apply_transitive(n) {\n  return clamp(n)\n}\n\nexport fn apply_qualified(n) {\n  return base.clamp(n)\n}\n",
    );

    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(risk.apply(99))\n  println(risk.apply(4))\n  println(risk.apply_transitive(99))\n  println(risk.apply_transitive(4))\n  println(risk.apply_qualified(99))\n  println(risk.apply_qualified(4))\n  println(clamp(99))\n}\n",
    );

    assert_eq!(output, "10\n4\n10\n4\n10\n4\n10\n");

    project.module(
        "cycle_a",
        "import cycle_b\nexport fn left() -> int { return cycle_b.right() }\n",
    );
    project.module(
        "cycle_b",
        "import cycle_a\nexport fn right() -> int { return 42 }\n",
    );
    let cycle_source = "import cycle_a\nfn main { println(cycle_a.left()) }\n";
    let cycle_error = error_in(&project, cycle_source);
    assert!(
        cycle_error.contains("Circular module import: cycle_a -> cycle_b -> cycle_a"),
        "the diagnostic should show the cycle in import order, got: {cycle_error}"
    );
    assert_eq!(
        cycle_error,
        error_in(&project, cycle_source),
        "the same cycle should produce the same diagnostic"
    );

    project.module("other", "export fn unrelated() -> int { return 7 }\n");
    project.module(
        "isolated",
        "export fn own() -> int { return unrelated() }\n",
    );
    let unrelated_error = error_in(
        &project,
        "import other\nimport isolated\nfn main { println(isolated.own()) }\n",
    );
    assert!(
        unrelated_error.contains("no function named 'unrelated'"),
        "a sibling import must not leak into an imported module's scope: {unrelated_error}"
    );
}

#[test]
fn a_function_that_is_not_exported_is_not_visible() {
    let project = Project::new("private");
    project.module(
        "risk",
        "export fn open(n) {\n  return n\n}\n\nfn secret(n) {\n  return n * 2\n}\n",
    );

    let error = error_in(
        &project,
        "import risk\n\nfn main {\n  println(risk.secret(2))\n}\n",
    );
    assert!(
        error.contains("risk.secret"),
        "the error should name the function, got: {error}"
    );
}

#[test]
fn a_function_from_a_module_that_was_not_imported_is_rejected() {
    // Resolution is driven by `import`, so a call into a module the program
    // never asked for is an error rather than a silent lookup failure.
    let error = error_of("fn main {\n  println(risk.penalise(90, 30))\n}\n");
    assert!(
        error.contains("risk.penalise"),
        "the error should name the function, got: {error}"
    );
}

#[test]
fn a_missing_module_is_an_error_that_says_where_it_looked() {
    let error = error_of("import nosuchmodule\n\nfn main {\n  println(1)\n}\n");
    assert!(
        error.contains("nosuchmodule"),
        "the error should name the module, got: {error}"
    );

    let project = Project::new("invalid_module_path");
    let source_dir = project.path().join("src");
    std::fs::create_dir_all(&source_dir).expect("create source directory");
    std::fs::write(
        project.path().join("escape.ax"),
        "export fn answer() -> int { return 42 }\n",
    )
    .expect("write a module outside the source directory");
    let source = "import \"../escape\"\nfn main { println(answer()) }\n";
    let file = source_dir.join("app.ax");
    let error =
        compile_to_wat_with_search_paths(source, file.to_str(), &[project.path().join("stdlib")])
            .expect_err("parent-directory imports must be refused")
            .to_string();
    assert!(
        error.contains("Invalid module path '../escape'"),
        "the diagnostic should identify the invalid path, got: {error}"
    );

    let empty_path_error = error_of("import \"\"\nfn main { println(1) }\n");
    assert!(
        empty_path_error.contains("Invalid module path ''"),
        "an empty import path should be rejected directly, got: {empty_path_error}"
    );
}

#[test]
fn the_wrong_number_of_arguments_is_rejected() {
    let project = Project::new("arity");
    project.module("risk", "export fn pair(a, b) {\n  return a + b\n}\n");
    let file = project.path().join("app.ax");
    std::fs::write(&file, "unused").expect("write the file");

    let error = compile_to_wat_with_search_paths(
        "import risk\n\nfn main {\n  println(risk.pair(1))\n}\n",
        file.to_str(),
        &[project.path().join("stdlib")],
    )
    .expect_err("one argument where two are expected")
    .to_string();

    assert!(
        error.contains("expects 2 arguments"),
        "the error should say what was expected, got: {error}"
    );
}

#[test]
fn an_imported_integer_result_is_printed_as_a_number() {
    // The bug this pins down: `infer_type` knew nothing about imported
    // functions, so their result came back `Unknown`, lowering read that as
    // "might be text", chose the two-value `println_str` import, and wrote a
    // module that failed WebAssembly validation with one value on the stack.
    let project = Project::new("int_result");
    project.module("risk", "export fn twice(n) {\n  return n * 2\n}\n");

    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(risk.twice(21))\n}\n",
    );

    assert_eq!(output, "42\n");
}

#[test]
fn a_modules_file_next_to_the_program_is_found() {
    // Resolution has to work from the file's own directory, or
    // `astrixa src/app.ax` and `astrixa ../src/app.ax` find different modules.
    let project = Project::new("sibling");
    std::fs::create_dir_all(project.path().join("src")).expect("create src");
    std::fs::write(
        project.path().join("src").join("helper.ax"),
        "export fn answer() {\n  return 42\n}\n",
    )
    .expect("write the module");

    let source = "import helper\n\nfn main {\n  println(helper.answer())\n}\n";
    let file = project.path().join("src").join("app.ax");
    std::fs::write(&file, source).expect("write the program");

    let (wat, imported) =
        compile_to_wat_with_search_paths(source, file.to_str(), &[]).expect("should compile");

    assert_eq!(imported, vec!["helper".to_string()]);
    assert!(
        wat::parse_str(&wat).is_ok(),
        "the generated module should be valid"
    );

    std::fs::create_dir_all(project.path().join("src").join("lib"))
        .expect("create nested module directory");
    std::fs::write(
        project.path().join("src").join("lib").join("math.v1.ax"),
        "export fn answer() -> int { return 42 }\n",
    )
    .expect("write dotted module path");
    let source = "import \"lib/math.v1\"\nfn main { println(answer()) }\n";
    let file = project.path().join("src").join("versioned.ax");
    let (wat, imported) =
        compile_to_wat_with_search_paths(source, file.to_str(), &[]).expect("compile submodule");
    assert_eq!(imported, vec!["lib/math.v1".to_string()]);
    assert!(
        wat::parse_str(&wat).is_ok(),
        "a dotted subdirectory module name should resolve its unqualified export"
    );
}

#[test]
fn a_private_helper_is_out_of_reach_of_the_importing_program() {
    // The helper is registered under its bare name so its own module can call
    // it, which is exactly why something has to stop the importing program from
    // doing the same. Without that, `export` would not mean anything.
    let project = Project::new("encapsulation");
    project.module(
        "risk",
        "fn floor(n) {\n  if n > 0 {\n    return n\n  }\n  return 0\n}\n\nexport fn safe(base, penalty) {\n  return floor(base - penalty)\n}\n",
    );

    let error = error_in(
        &project,
        "import risk\n\nfn main {\n  println(floor(5))\n}\n",
    );

    assert!(
        error.contains("private to module 'risk'"),
        "the error should explain why, got: {error}"
    );
}

#[test]
fn two_modules_cannot_both_define_the_same_private_helper() {
    // Private functions share one namespace, because they are registered under
    // their bare names. Rather than let one silently shadow the other, the
    // collision is reported.
    let project = Project::new("collision");
    project.module(
        "a",
        "fn helper() {\n  return 1\n}\n\nexport fn go() {\n  return helper()\n}\n",
    );
    project.module(
        "b",
        "fn helper() {\n  return 2\n}\n\nexport fn go() {\n  return helper()\n}\n",
    );

    let file = project.path().join("app.ax");
    std::fs::write(&file, "unused").expect("write the file");
    let error = compile_to_wat_with_search_paths(
        "import a\nimport b\n\nfn main {\n  println(a.go())\n}\n",
        file.to_str(),
        &[project.path().join("stdlib")],
    )
    .expect_err("two modules with the same private helper")
    .to_string();

    assert!(
        error.contains("private function 'helper'"),
        "the error should name the collision, got: {error}"
    );

    let duplicate = Project::new("duplicate_export");
    duplicate.module(
        "single",
        "export fn same() -> int { return 1 }\nexport fn same() -> int { return 2 }\n",
    );
    let error = error_in(&duplicate, "import single\nfn main { println(same()) }\n");
    assert!(
        error.contains("function 'single.same' is declared more than once"),
        "duplicate exports from one module should reach declaration validation, got: {error}"
    );
    assert!(
        !error.contains("exported by more than one imported module"),
        "duplicate declarations in one module are not an import ambiguity: {error}"
    );
}

// ----------------------------------------------- calling an import unqualified

#[test]
fn an_imported_function_can_be_called_without_the_module_name() {
    let project = Project::new("unqualified");
    project.module(
        "risk",
        "export fn penalise(base, penalty) {\n  return base - penalty\n}\n",
    );

    // `import` reads as bringing names into scope, so `penalise(..)` is what a
    // reader expects. It used to resolve to nothing, because the loader has
    // already renamed the function to `risk.penalise` by the time the name is
    // read.
    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(penalise(90, 30))\n}\n",
    );

    assert_eq!(output, "60\n");
}

#[test]
fn both_spellings_of_an_imported_call_work_in_one_program() {
    let project = Project::new("both_spellings");
    project.module(
        "math",
        "export fn add(a, b) {\n  return a + b\n}\nexport fn double(n) {\n  return n * 2\n}\n",
    );

    let output = run(
        &project,
        "import math\n\nfn main {\n  println(add(2, 3))\n  println(math.add(4, 5))\n  println(double(10))\n  println(math.double(20))\n}\n",
    );

    assert_eq!(output, "5\n9\n20\n40\n");
}

#[test]
fn both_spellings_of_an_imported_call_check_their_arguments() {
    let project = Project::new("arg_types");
    project.module("guard", "export fn zeroes(text: string) {\n  return 0\n}\n");

    // The qualified arm walked the arguments and compared none of them, so
    // `guard.zeroes(42)` compiled while `zeroes(42)` did not — only the spelling
    // differed, and the qualified one is the spelling a module prefix forces.
    let qualified = error_in(
        &project,
        "import guard\n\nfn main {\n  println(guard.zeroes(42))\n}\n",
    );
    assert!(
        qualified.contains("argument 0 of function 'guard.zeroes' expects String, got Int"),
        "unexpected message: {qualified}"
    );

    let bare = error_in(
        &project,
        "import guard\n\nfn main {\n  println(zeroes(42))\n}\n",
    );
    assert!(
        bare.contains("argument 0 of function 'guard.zeroes' expects String, got Int"),
        "unexpected message: {bare}"
    );

    // The call both spellings accept is unchanged, and the annotation on the
    // parameter is what lets text through at all — an unannotated one is `int`.
    let output = run(
        &project,
        "import guard\n\nfn main {\n  println(guard.zeroes(\"a\"))\n  println(zeroes(\"b\"))\n}\n",
    );
    assert_eq!(output, "0\n0\n");
}

#[test]
fn a_function_the_program_declares_wins_over_an_import_of_the_same_name() {
    let project = Project::new("shadow");
    project.module("math", "export fn add(a, b) {\n  return a + b\n}\n");

    // The local is the one the program's own text refers to, so the import must
    // not quietly take its place. `math.add` is still reachable when wanted.
    let output = run(
        &project,
        "import math\n\nfn add(a, b) {\n  return a * 100\n}\n\nfn main {\n  println(add(1, 2))\n  println(math.add(3, 4))\n}\n",
    );

    assert_eq!(output, "100\n7\n");

    imported_string_module_functions_win_over_string_utilities();
    builtin_string_utilities_remain_available_without_an_imported_override();
}

#[test]
fn a_name_exported_by_two_imported_modules_has_to_be_qualified() {
    let project = Project::new("ambiguous");
    project.module("one", "export fn shared(n) {\n  return 1\n}\n");
    project.module("two", "export fn shared(n) {\n  return 2\n}\n");

    // Choosing one would make the program's meaning depend on import order, so
    // the error names both candidates instead.
    let error = error_in(
        &project,
        "import one\nimport two\n\nfn main {\n  println(shared(0))\n}\n",
    );

    assert!(
        error.contains("one.shared") && error.contains("two.shared"),
        "the error should name both candidates, got: {error}"
    );
}

#[test]
fn a_qualified_call_to_an_ambiguous_name_still_works() {
    let project = Project::new("ambiguous_qualified");
    project.module("one", "export fn shared(n) {\n  return 1\n}\n");
    project.module("two", "export fn shared(n) {\n  return 2\n}\n");

    let output = run(
        &project,
        "import one\nimport two\n\nfn main {\n  println(one.shared(0))\n  println(two.shared(0))\n}\n",
    );

    assert_eq!(output, "1\n2\n");
}

#[test]
fn an_unqualified_call_inside_a_loop_body_is_qualified() {
    let project = Project::new("in_loop");
    project.module("math", "export fn twice(n) {\n  return n * 2\n}\n");

    // The rewrite has to reach into nested bodies, not just the top level of a
    // function. A pass that only handled the outermost statements would leave
    // this one broken while the simple case passed.
    let output = run(
        &project,
        "import math\n\nfn main {\n  let t = 0\n  for i in 0..4 {\n    t = t + twice(i)\n  }\n  println(t)\n}\n",
    );

    assert_eq!(output, "12\n");
}

#[test]
fn a_private_import_still_cannot_be_called_unqualified() {
    let project = Project::new("private_unqualified");
    project.module(
        "risk",
        "fn hidden() {\n  return 7\n}\nexport fn shown() {\n  return 1\n}\n",
    );

    // Qualifying a name must not become a way around `export`. A private
    // function is not in the exported set, so it is never a candidate.
    let error = error_in(
        &project,
        "import risk\n\nfn main {\n  println(hidden())\n}\n",
    );

    assert!(
        !error.is_empty(),
        "a private function must not be callable unqualified"
    );
}

// --------------------------------------- calls nested inside an expression

// The tests above all have the imported call as the whole of an argument or the
// whole of a `println`. The pass that qualifies them walks expressions, so a
// call sitting *inside* one — under a comparison, a `match`, a minus sign, a
// record field — is a different traversal, and each of these failed with "no
// function named 'double' is declared" before the walk was made exhaustive. The
// module below is the same `math` in each case, so what these are testing is
// where the call sits, not what it computes.

#[test]
fn an_imported_call_inside_a_comparison_is_qualified() {
    let project = Project::new("nested_comparison");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    // Every comparison operator, one `if` each. Six arms were missing rather
    // than one, and covering only `==` would have left the other five to be
    // found by whoever wrote `if double(3) <= 6` next.
    //
    // Half of them are false on purpose, and the false ones are the ones that
    // tell the operators apart: `6 < 6` and `6 <= 6` differ only in the
    // direction one bit is read, so an answer of all ones would pass for a
    // rewrite that mapped `<` onto `<=`.
    let output = run(
        &project,
        "import math\n\nfn main {\n  if double(3) == 6 { println(1) } else { println(0) }\n  if double(3) != 6 { println(1) } else { println(0) }\n  if double(3) < 6 { println(1) } else { println(0) }\n  if double(3) <= 6 { println(1) } else { println(0) }\n  if double(3) > 6 { println(1) } else { println(0) }\n  if double(3) >= 6 { println(1) } else { println(0) }\n}\n",
    );

    assert_eq!(output, "1\n0\n0\n1\n0\n1\n");
}

#[test]
fn an_imported_call_inside_a_logical_expression_is_qualified() {
    let project = Project::new("nested_logical");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    // `&&` and `||` were walked already; what was not walked was what sat
    // under them. A boolean operand cannot be a bare call — calls return
    // integers — so every imported call reachable through a logical operator
    // arrives through a comparison, and this is the shape that used to fail.
    let output = run(
        &project,
        "import math\n\nfn main {\n  if double(3) == 6 && triple(2) == 6 { println(7) } else { println(0) }\n  if double(3) == 6 || triple(2) == 7 { println(8) } else { println(0) }\n}\n",
    );

    assert_eq!(output, "7\n8\n");
}

#[test]
fn an_imported_call_as_a_match_scrutinee_is_qualified() {
    let project = Project::new("nested_scrutinee");
    project.module("math", "export fn double(n) {\n  return n * 2\n}\n");

    // The scrutinee is an expression in its own right, one layer inside the
    // `Match` node. Reaching the arms and not the scrutinee would make the
    // selection work on a name the checker had already rejected.
    let output = run(
        &project,
        "import math\n\nfn main {\n  println(match double(3) {\n    6 => 100\n    _ => 0\n  })\n}\n",
    );

    assert_eq!(output, "100\n");
}

#[test]
fn an_imported_call_inside_a_match_arm_is_qualified() {
    let project = Project::new("nested_arm");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    // Both bodies that run, and the one that does not: an arm's body is an
    // expression like any other, and there is one per arm rather than one per
    // `match`.
    let output = run(
        &project,
        "import math\n\nfn main {\n  println(match 2 {\n    1 => double(3)\n    2 => triple(3)\n    _ => 0\n  })\n}\n",
    );

    assert_eq!(output, "9\n");
}

#[test]
fn an_imported_call_under_negation_is_qualified() {
    let project = Project::new("nested_neg");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    // `-x` is a `Neg` around its operand, not a property of the number, so the
    // operand is a container exactly as an `if` condition is. Two of them,
    // because one would pass for the wrong reason if only the first operand of
    // a rewrite were reached.
    let output = run(
        &project,
        "import math\n\nfn main {\n  println(-double(3))\n  println(-triple(4))\n}\n",
    );

    assert_eq!(output, "-6\n-12\n");
}

#[test]
fn an_imported_call_in_a_record_field_value_is_qualified() {
    let project = Project::new("nested_record");
    project.module("math", "export fn double(n) {\n  return n * 2\n}\n");

    // A record literal's *name* and its field names are declarations and stay
    // as written; only the values are expressions. Missing the values leaves
    // `P { x: double(3) }` with an unqualified call inside a constructor, which
    // is the same failure one layer further in.
    let output = run(
        &project,
        "import math\n\nstruct P { x: int, y: int }\n\nfn main {\n  let p = P { x: double(3), y: 4 }\n  println(p.x)\n  println(p.y)\n}\n",
    );

    assert_eq!(output, "6\n4\n");
}

#[test]
fn an_imported_call_under_a_field_read_is_qualified() {
    let project = Project::new("nested_field");
    project.module("math", "export fn double(n) {\n  return n * 2\n}\n");

    // `wrap(double(3)).x`: the field name is fixed by the declaration, but the
    // base is an expression, and here it is a call whose *argument* is the
    // imported one. Both recursions have to happen — into the base, and then
    // into the arguments — for this to reach `double`.
    let output = run(
        &project,
        "import math\n\nstruct P { x: int }\n\nfn wrap(n) {\n  return P { x: n }\n}\n\nfn main {\n  println(wrap(double(3)).x)\n}\n",
    );

    assert_eq!(output, "6\n");
}

#[test]
fn an_imported_call_as_a_module_call_argument_is_qualified() {
    let project = Project::new("nested_module_call");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    // `math.double(triple(2))` has both spellings in one expression, and only
    // one of them may be touched: the qualified callee is written out and must
    // come back byte for byte, while the bare argument under it is not. A pass
    // that requalified the callee would be harmless here and wrong on a module
    // that is imported under a different name than the one it exports.
    let output = run(
        &project,
        "import math\n\nfn main {\n  println(math.double(triple(2)))\n  println(math.triple(double(4)))\n}\n",
    );

    assert_eq!(output, "12\n24\n");
}

#[test]
fn an_ambiguous_imported_call_inside_a_nested_expression_is_still_an_error() {
    let project = Project::new("nested_ambiguous");
    project.module("one", "export fn shared(n) {\n  return 1\n}\n");
    project.module("two", "export fn shared(n) {\n  return 2\n}\n");

    // The diagnostic has to survive being reached through a new arm. Before the
    // comparisons were walked, `shared(0) == 1` never reached the resolver at
    // all, so the ambiguity was reported as a missing function — a different
    // message about a different problem, pointing at the wrong fix.
    let error = error_in(
        &project,
        "import one\nimport two\n\nfn main {\n  if shared(0) == 1 {\n    println(1)\n  } else {\n    println(0)\n  }\n}\n",
    );

    assert!(
        error.contains("exported by more than one imported module"),
        "the ambiguity should be reported as ambiguity, got: {error}"
    );
    assert!(
        error.contains("one.shared") && error.contains("two.shared"),
        "the error should name both candidates, got: {error}"
    );
}

// --------------------------------------- statements that hold expressions

// The previous section walked expressions. Three *statements* hold expressions
// of their own and were copied wholesale instead — the expression inside them
// never reached the resolver, so `p.x = double(3)` failed with "no function
// named 'double' is declared" one line after `p.x = 6` compiled. Each test
// below puts an imported call in one of those positions and runs the program.

#[test]
fn an_imported_call_in_a_field_assignment_is_qualified() {
    let project = Project::new("stmt_field_assign");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    // The value is the main case, and both spellings appear in it: the bare
    // `double(3)` is the one that used to fail, and `math.triple(4)` is the
    // control — a qualified call in the same statement must come back untouched.
    // The third line puts an imported call in the *base* instead, as the argument
    // of a call whose result is being written through. That record is discarded
    // immediately, so nothing after it can be asserted on; what it is here for is
    // that compiling it at all requires the base to be walked too.
    let output = run(
        &project,
        "import math\n\nstruct P { x: int, y: int }\n\nfn pick(n) {\n  return P { x: n, y: n }\n}\n\nfn main {\n  let p = P { x: 0, y: 0 }\n  p.x = double(3)\n  p.y = math.triple(4)\n  pick(double(5)).x = 1\n  println(p.x)\n  println(p.y)\n}\n",
    );

    assert_eq!(output, "6\n12\n");
}

#[test]
fn an_imported_call_inside_a_panic_message_is_qualified() {
    let project = Project::new("stmt_panic");
    project.module("math", "export fn double(n) {\n  return n * 2\n}\n");

    // The message of a `panic` is an expression, and the ordinary one — a string
    // literal — has nothing inside it to qualify, which is how this went
    // unnoticed. Here the message is a local call whose *argument* is the
    // imported one, so the message the host receives is the proof that the
    // argument was resolved: if `double(3)` had been left alone the program would
    // not have compiled at all. `panic` records the message and then traps, which
    // is why this goes through `run_until_panic` rather than `run`.
    let output = run_until_panic(
        &project,
        "import math\n\nfn tag(n) {\n  return \"boom\"\n}\n\nfn main {\n  panic(tag(double(3)))\n}\n",
    );

    assert_eq!(output, "boom\n");
}

#[test]
fn an_imported_call_inside_both_branches_of_an_if_else_is_qualified() {
    // Was `an_imported_call_inside_try_and_catch_bodies_is_qualified`, and the
    // property it was written for is unchanged: a two-branch construct holds
    // two statement lists, and both have to be walked for import
    // qualification. The `try`/`catch` that used to carry the two lists is now
    // rejected (RFC 0011 §4.3), so the `if`/`else` carries them. Each branch
    // holds a *bare* call, so the program does not compile unless both lists
    // are walked — that is the pin, at type-check time rather than at run
    // time. The `else` branch wraps its bare call in a qualified one
    // (`math.triple(double(4))`, the nesting `an_ambiguous_imported_call_inside_a_nested_expression_is_still_an_error`
    // uses the other way up), which is the original test's control: a name that
    // was already qualified must survive being carried across a rebuilt list
    // unchanged. Only the `then` branch runs, so its output is what proves the
    // runtime side.
    let project = Project::new("stmt_if_else_branches");
    project.module(
        "math",
        "export fn double(n) {\n  return n * 2\n}\nexport fn triple(n) {\n  return n * 3\n}\n",
    );

    let output = run(
        &project,
        "import math\n\nfn main {\n  if 1 {\n    println(double(3))\n  } else {\n    println(math.triple(double(4)))\n  }\n}\n",
    );

    assert_eq!(output, "6\n");
}

// --------------------------------------- an imported struct

// A struct is a declaration, not a value, so `import` did not bring one in: the
// loader rewrote only functions, and a program that named another module's
// record got "no record named 'Point' is declared" even though the module that
// declared it was imported. The tests below put a record's *name* in every
// position an importing file can write one — a parameter, a return type, and a
// record literal — in both spellings, the bare one and the `module.Struct` one,
// and run the program so the value that comes back is the proof that the two
// sides agreed.

/// A module that declares one record and exports functions that take it, read a
/// field off it, and swap its fields. Its own source uses the bare `Point`,
/// because that is how a person writes a record they declared in the file in
/// front of them — and the loader is what turns it into `shapes.Point` for the
/// records table the checker runs against.
fn point_module() -> &'static str {
    "struct Point { x: int, y: int }\n\nexport fn origin() -> Point {\n  return Point { x: 1, y: 2 }\n}\n\nexport fn get_x(p: Point) -> int {\n  return p.x\n}\n\nexport fn swap(p: Point) -> Point {\n  return Point { x: p.y, y: p.x }\n}\n\nexport fn points() -> array<Point> {\n  return [Point { x: 7, y: 8 }, Point { x: 9, y: 10 }]\n}\n\nexport fn grid() -> array<array<Point>> {\n  return [[Point { x: 11, y: 12 }]]\n}\n\nexport fn first_x(points: array<Point>) -> int {\n  return points[0].x\n}\n"
}

#[test]
fn an_imported_struct_can_be_constructed_and_read_with_its_qualified_name() {
    let project = Project::new("struct_qualified_lit");
    project.module("shapes", point_module());

    // The qualified spelling is the one that has no name of its own in the
    // program, so it is the case that cannot have worked before this: the record
    // literal is built and a field is read off it in the same program.
    let output = run(
        &project,
        "import shapes\n\nfn main {\n  let p = shapes.Point { x: 3, y: 4 }\n  println(p.x)\n  println(p.y)\n  println(shapes.get_x(p))\n}\n",
    );

    assert_eq!(output, "3\n4\n3\n");
}

#[test]
fn an_imported_struct_can_be_constructed_with_its_bare_name() {
    let project = Project::new("struct_bare_lit");
    project.module("shapes", point_module());

    // The bare spelling is the one a person reaches for first, and it is only
    // unambiguous when no local record and no other module claims the name —
    // which is what this program is. The result is the same value as the
    // qualified one, so the two names are proved to be one record.
    let output = run(
        &project,
        "import shapes\n\nfn main {\n  let p = Point { x: 5, y: 6 }\n  println(p.x)\n  println(shapes.get_x(p))\n}\n",
    );

    assert_eq!(output, "5\n5\n");
}

#[test]
fn an_imported_struct_can_name_a_parameter_in_both_spellings() {
    let project = Project::new("struct_param");
    let mut module = point_module().to_string();
    module.push_str("\nexport fn get_x_inferred(p) -> int {\n  return p.x\n}\n");
    project.module("shapes", &module);

    // Both forms of the annotation in one program, each calling into the module
    // with the module's own value. If the bare `Point` were a different type
    // than the `shapes.Point` that arrives, `get_x` would reject the argument.
    let output = run(
        &project,
        "import shapes\n\nstruct Holder { point: Point }\n\nfn holder_x(holder: Holder) -> int {\n  return holder.point.x\n}\n\nfn via_bare(p: Point) -> int {\n  return p.x\n}\n\nfn via_qualified(p: shapes.Point) -> int {\n  return p.y\n}\n\nfn via_bare_array(points: array<Point>) -> int {\n  return points[0].x\n}\n\nfn via_qualified_grid(grid: array<array<shapes.Point>>) -> int {\n  return grid[0][0].y\n}\n\nfn main {\n  println(via_bare(shapes.origin()))\n  println(via_qualified(shapes.origin()))\n  let holder = Holder { point: shapes.origin() }\n  println(holder_x(holder))\n  let points: array<Point> = shapes.points()\n  println(via_bare_array(points))\n  let grid: array<array<shapes.Point>> = shapes.grid()\n  println(via_qualified_grid(grid))\n  println(shapes.first_x(points))\n  let local_point = Point { x: 13, y: 14 }\n  println(shapes.get_x_inferred(local_point))\n}\n",
    );

    assert_eq!(output, "1\n2\n1\n7\n12\n7\n13\n");
}

#[test]
fn an_imported_struct_can_name_a_return_type_in_both_spellings() {
    let project = Project::new("struct_return");
    project.module("shapes", point_module());

    // A return type is the position where the two spellings have to agree on
    // more than a field: the value handed back is constructed by the module and
    // read by the program, so a mismatch would show up as a wrong field or a
    // missing one rather than as a compile error.
    let output = run(
        &project,
        "import shapes\n\nfn as_bare() -> Point {\n  return shapes.origin()\n}\n\nfn as_qualified() -> shapes.Point {\n  return shapes.origin()\n}\n\nfn main {\n  println(as_bare().x)\n  println(as_qualified().y)\n}\n",
    );

    assert_eq!(output, "1\n2\n");
}

#[test]
fn a_module_call_returning_an_imported_struct_can_be_read_directly() {
    let project = Project::new("struct_call_chain");
    project.module("shapes", point_module());

    // The shortest form there is: the module's function returns its own record,
    // and the program reads a field off the result without binding it. It is
    // also the position where the module's *own* body is the thing under test:
    // `origin` constructs a bare `Point` and returns it, so a failure to carry
    // the record's name across the import shows up here as a missing field on
    // the module's side rather than on the program's.
    let output = run(
        &project,
        "import shapes\n\nfn main {\n  println(shapes.origin().x)\n  println(shapes.origin().y)\n}\n",
    );

    assert_eq!(output, "1\n2\n");
}

#[test]
fn an_imported_struct_holding_a_computed_field_round_trips() {
    let project = Project::new("struct_computed");
    project.module("shapes", point_module());
    project.module("math", "export fn double(n) {\n  return n * 2\n}\n");

    // A record whose field values are imported calls, built by the program and
    // then handed back to the module. The import qualification and the record
    // name qualification are two different rewrites that both have to land on
    // the same literal, and only running the program shows that they did.
    let output = run(
        &project,
        "import shapes\nimport math\n\nfn main {\n  let p = shapes.Point { x: double(3), y: math.double(4) }\n  println(shapes.get_x(p))\n  println(shapes.swap(p).y)\n}\n",
    );

    assert_eq!(output, "6\n6\n");
}

#[test]
fn a_module_defines_and_uses_its_own_struct_in_bare_form() {
    let project = Project::new("struct_local_source");
    project.module("shapes", point_module());

    // The premise of the whole feature: a module's source uses the bare name
    // for the record it declares, in a signature, a return type, and a record
    // literal all at once. The rewrite into `shapes.Point` happens inside the
    // loader, so nothing here can see it — all that is observable is that the
    // program compiles and the values are the ones the source says.
    let output = run(
        &project,
        "import shapes\n\nfn main {\n  println(shapes.origin().x)\n  println(shapes.origin().y)\n  println(shapes.get_x(shapes.swap(shapes.origin())))\n}\n",
    );

    assert_eq!(output, "1\n2\n2\n");
}

#[test]
fn a_module_can_construct_its_own_struct_with_a_bare_literal() {
    let project = Project::new("struct_local_literal");
    project.module(
        "shapes",
        "struct Point { x: int, y: int }\n\nexport fn origin() -> Point {\n  return Point { x: 1, y: 2 }\n}\n\nexport fn get_x(p: Point) -> int {\n  return p.x\n}\n",
    );

    // The literal is the piece that only the whole-body rewrite reaches: the
    // record's name sits inside an expression, not in a type annotation, and
    // before this fix the checker never saw it as `shapes.Point`.
    let output = run(
        &project,
        "import shapes\n\nfn main {\n  println(shapes.get_x(shapes.origin()))\n}\n",
    );

    assert_eq!(output, "1\n");
}

#[test]
fn a_local_struct_and_an_imported_struct_of_the_same_name_stay_distinct() {
    let project = Project::new("struct_same_name");
    project.module("shapes", point_module());

    // The case that decides whether the bare spelling is safe at all. The
    // program declares its own `Point` with two fields and the module declares
    // a different `Point`. The bare name must mean the local one — the same
    // shadowing rule a function name obeys — and the imported one must still be
    // reachable by its qualified name, with both records keeping their own
    // fields.
    let output = run(
        &project,
        "import shapes\n\nstruct Point { x: int, y: int }\n\nfn main {\n  let local = Point { x: 10, y: 20 }\n  let imported = shapes.Point { x: 1, y: 2 }\n  println(local.y)\n  println(imported.x)\n  println(shapes.get_x(imported))\n}\n",
    );

    assert_eq!(output, "20\n1\n1\n");
}

#[test]
fn a_struct_name_exported_by_two_modules_has_to_be_qualified() {
    let project = Project::new("struct_ambiguous");
    project.module(
        "shapes",
        "struct Point { x: int }\n\nexport fn origin() -> Point {\n  return Point { x: 1 }\n}\n",
    );
    project.module(
        "grid",
        "struct Point { x: int, y: int }\n\nexport fn origin() -> Point {\n  return Point { x: 2, y: 3 }\n}\n",
    );

    // Two modules may declare the same name, and the program has no way to say
    // which it means by writing the bare form — so the bare form is refused
    // rather than guessed, and the error names both candidates and the spelling
    // that resolves it. This is the same rule an ambiguous function name obeys.
    let error = error_in(
        &project,
        "import shapes\nimport grid\n\nfn main {\n  let p = Point { x: 1 }\n  println(p.x)\n}\n",
    );

    assert!(
        error.contains("exported by more than one imported module"),
        "the ambiguity should be reported as ambiguity, got: {error}"
    );
    assert!(
        error.contains("shapes.Point") && error.contains("grid.Point"),
        "the error should name both candidates, got: {error}"
    );

    let annotation_error = error_in(
        &project,
        "import shapes\nimport grid\nfn take(point: Point) -> int { return 1 }\nfn main { println(1) }\n",
    );
    assert!(
        annotation_error.contains("struct exported by more than one imported module"),
        "an ambiguous imported type annotation should report ambiguity, got: {annotation_error}"
    );
    assert!(
        annotation_error.contains("grid.Point") && annotation_error.contains("shapes.Point"),
        "the diagnostic should name both record types, got: {annotation_error}"
    );

    let field_error = error_in(
        &project,
        "import shapes\nimport grid\nstruct Holder { point: Point }\nfn main { println(1) }\n",
    );
    assert!(
        field_error.contains("struct exported by more than one imported module"),
        "an ambiguous imported record field type should report ambiguity, got: {field_error}"
    );
    assert!(
        field_error.contains("grid.Point") && field_error.contains("shapes.Point"),
        "the diagnostic should name both field-type candidates, got: {field_error}"
    );

    // And the qualified spelling of each still works, with each record keeping
    // its own fields — which is what makes refusing the bare one a real choice
    // rather than a dead end.
    let output = run(
        &project,
        "import shapes\nimport grid\n\nfn main {\n  let s = shapes.Point { x: 7 }\n  let g = grid.Point { x: 8, y: 9 }\n  println(s.x)\n  println(g.y)\n}\n",
    );

    assert_eq!(output, "7\n9\n");

    let duplicate = Project::new("duplicate_record");
    duplicate.module(
        "shapes",
        "struct Point { x: int }\nstruct Point { y: int }\nexport fn origin() -> Point { return Point { x: 1 } }\n",
    );
    let duplicate_error = error_in(
        &duplicate,
        "import shapes\nfn main { println(origin().x) }\n",
    );
    assert!(
        duplicate_error.contains("record 'shapes.Point' is declared more than once"),
        "duplicate records in one module should reach declaration validation, got: {duplicate_error}"
    );
    assert!(
        !duplicate_error.contains("struct exported by more than one imported module"),
        "duplicate declarations in one module are not an import ambiguity: {duplicate_error}"
    );
}

#[test]
fn an_unknown_struct_name_in_an_annotation_is_rejected() {
    let project = Project::new("struct_unknown");
    project.module("shapes", point_module());

    // The name is not a record the program declares and not one any imported
    // module exports, so it cannot be rewritten to anything. It has to be an
    // error naming the type that was written, not a later "has no field" on the
    // first use — which is the position this is in, since the annotation is the
    // only place the name appears.
    let error = error_in(
        &project,
        "import shapes\n\nfn f(p: Missing) -> int {\n  return p.x\n}\n\nfn main {\n  println(1)\n}\n",
    );

    assert!(
        error.contains("unknown type 'Missing'"),
        "the unknown name should be reported as an unknown type, got: {error}"
    );
}

#[test]
fn an_imported_struct_is_the_type_of_a_value_passed_back_into_the_module() {
    let project = Project::new("struct_round_trip");
    project.module("shapes", point_module());

    // The round trip is the whole point of the feature: the program builds the
    // module's record, hands it back to the module's function, and reads what
    // comes back. Every link has to hold the same type name for this to be one
    // value and not a coincidence of layout.
    let output = run(
        &project,
        "import shapes\n\nfn main {\n  let p = shapes.Point { x: 4, y: 5 }\n  let q = shapes.swap(p)\n  println(q.x)\n  println(q.y)\n  println(shapes.get_x(q))\n}\n",
    );

    assert_eq!(output, "5\n4\n5\n");
}

fn imported_string_module_functions_win_over_string_utilities() {
    let project = Project::new("string_module_shadow");
    project.module(
        "string",
        "export fn contains(text: string, needle: string) -> int {\n  return 42\n}\n\
         export fn starts_with(text: string, prefix: string) -> int {\n  return 43\n}\n\
         export fn ends_with(text: string, suffix: string) -> int {\n  return 44\n}\n\
         export fn trim(text: string) -> int {\n  return 7\n}\n",
    );

    let output = run(
        &project,
        "import string\n\nfn main {\n  println(string.contains(\"abc\", \"b\"))\n  println(string.starts_with(\"abc\", \"a\"))\n  println(string.ends_with(\"abc\", \"c\"))\n  println(string.trim(\"  abc  \"))\n}\n",
    );

    assert_eq!(output, "42\n43\n44\n7\n");
}

fn builtin_string_utilities_remain_available_without_an_imported_override() {
    let project = Project::new("string_builtins_normal");
    let output = run(
        &project,
        "fn main {\n  println(string.contains(\"abc\", \"b\"))\n  println(string.starts_with(\"abc\", \"a\"))\n  println(string.ends_with(\"abc\", \"c\"))\n  println(string.trim(\"  abc  \"))\n}\n",
    );

    assert_eq!(output, "1\n1\n1\nabc\n");
}
