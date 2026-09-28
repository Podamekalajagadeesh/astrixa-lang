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

/// Run a program in `wasmi` with the standard host functions, and return what it
/// printed. Integer printing is all these tests need; the module functions are
/// integer-valued.
fn run(project: &Project, source: &str) -> String {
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
            "print_str",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
                let memory = memory_of(&caller);
                let bytes = memory.data(&caller);
                let text =
                    String::from_utf8_lossy(&bytes[ptr as usize..ptr as usize + len as usize])
                        .into_owned();
                caller.data_mut().output.push_str(&text);
            },
        )
        .expect("print_str import");

    linker
        .func_wrap(
            "env",
            "println_str",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
                let memory = memory_of(&caller);
                let bytes = memory.data(&caller);
                let text =
                    String::from_utf8_lossy(&bytes[ptr as usize..ptr as usize + len as usize])
                        .into_owned();
                caller.data_mut().output.push_str(&text);
                caller.data_mut().output.push('\n');
            },
        )
        .expect("println_str import");

    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate against the provided imports");

    // `main` is generated as `(result i32)`, so that is the signature to call it
    // through; `()` would not match the module's own type.
    let main = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("the module should export main");
    main.call(&mut store, ()).expect("main should run");

    store.data().output.clone()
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
fn an_imported_function_runs_and_returns_its_value() {
    let project = Project::new("basic");
    project.module(
        "risk",
        "export fn penalise(base, penalty) {\n  if base > penalty {\n    return base - penalty\n  }\n  return 0\n}\n",
    );

    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(risk.penalise(90, 30))\n}\n",
    );

    assert_eq!(output, "60\n");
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
        "risk",
        "import base\n\nexport fn apply(n) {\n  return base.clamp(n)\n}\n",
    );

    let output = run(
        &project,
        "import risk\n\nfn main {\n  println(risk.apply(99))\n  println(risk.apply(4))\n}\n",
    );

    assert_eq!(output, "10\n4\n");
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
