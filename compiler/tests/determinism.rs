//! Reproducible compilation: one source, one output — across processes.
//!
//! Determinism is not a nicety for a compiler whose output is meant to be
//! compared, cached, or eventually agreed upon: two builds of the same source
//! must produce the same bytes. This file pins the import-order half of that
//! contract, which is the part that was broken.
//!
//! The bug: `collect_stdlib_imports` returned a `HashSet`, and a `HashSet`'s
//! iteration order is seeded *per process*. The import section is emitted by
//! iterating that set, so every compilation of a program using several host
//! builtins produced a differently-ordered `(import ...)` block — and with it
//! different imported function indices in the binary — while every other byte
//! of the output stayed identical. Within one process the order looked
//! stable, which is why repeated calls in a test could not see it; only
//! separate processes could. The test below therefore runs the compiler as
//! fresh child processes rather than calling the pipeline twice.
//!
//! Two smaller orderings are pinned here too: the module list returned by the
//! pipeline (a `HashMap`'s keys), and the candidate list in the
//! more-than-one-module struct conflict message (built by iterating a
//! `HashMap` of modules). Both are import-path output, both were seeded per
//! process.

use std::path::PathBuf;
use std::process::Command;

use astrixa::pipeline::compile_to_wat_with_search_paths;

/// A wide program: one call per host import family, so the import section has
/// enough entries for an unordered collection to show itself.
const WIDE: &str = r#"
fn main {
  println(1)
  print(2)
  let s = "hello"
  let t = "world"
  println(len(s))
  if s == t {
    println(0)
  } else {
    println(1)
  }
  let n = input()
  println(n)
  println(abs(0 - 5))
  println(pow(2, 10))
  println(sqrt(16))
  println(min(3, 9))
  println(max(3, 9))
  println(rand(100))
  println(time())
  sleep(0)
  println(hash(s))
  exit(0)
}
"#;

/// The import names this program must pull in — every family the fixture
/// touches, so a silently dropped import fails here rather than at link time.
const EXPECTED_IMPORTS: &[&str] = &[
    "abs",
    "exit",
    "hash",
    "input",
    "len",
    "max",
    "min",
    "pow",
    "print_int",
    "println_int",
    "println_text",
    "rand",
    "sleep",
    "sqrt",
    "string_eq",
    "time",
];

/// The `(import "env" "name"` entries of a WAT module, in file order.
fn import_names(wat: &str) -> Vec<String> {
    wat.lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            let rest = trimmed.strip_prefix("(import \"env\" \"")?;
            let name = rest.split('"').next()?;
            Some(name.to_string())
        })
        .collect()
}

#[test]
fn repeated_cross_process_builds_produce_identical_wat() {
    // Six separate processes. One process would only prove the order is stable
    // within itself — which it already was, seeded once and reused — and two
    // would leave a coin flip's worth of doubt. Six runs of the same binary on
    // the same input give every run its own seed; identical bytes across all
    // of them is the contract.
    let dir = std::env::temp_dir().join(format!("astrixa_determinism_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the test directory");

    let source_path = dir.join("wide.ax");
    std::fs::write(&source_path, WIDE).expect("write the fixture");

    let compiler = env!("CARGO_BIN_EXE_astrixa");
    let runs = 6;
    let mut outputs: Vec<String> = Vec::new();
    for i in 0..runs {
        let out_path = dir.join(format!("out_{i}.wat"));
        let status = Command::new(compiler)
            .arg(&source_path)
            .arg("--output")
            .arg(&out_path)
            // The compiler prints the whole module to stdout; the file is the
            // artefact under test. Stderr stays inherited so a failing child
            // explains itself.
            .stdout(std::process::Stdio::null())
            .status()
            .expect("the compiler binary should run");
        assert!(status.success(), "compilation {i} should succeed");
        outputs.push(std::fs::read_to_string(&out_path).expect("read the WAT"));
    }

    let first = &outputs[0];
    for (i, output) in outputs.iter().enumerate().skip(1) {
        assert_eq!(
            first, output,
            "process {i} produced different bytes than process 0 — \
             the output is not reproducible across runs"
        );
    }

    // The module is valid, not merely stable: a deterministic broken output
    // would satisfy the loop above.
    wat::parse_str(first).expect("the generated WAT should parse");

    // Every import the fixture needs is present — nothing was dropped while
    // the ordering was being fixed — and the section is in sorted order, the
    // order `BTreeSet` iteration guarantees and the reason the runs agree.
    let names = import_names(first);
    for expected in EXPECTED_IMPORTS {
        assert!(
            names.iter().any(|n| n == expected),
            "the import section should include {expected}; got {names:?}"
        );
    }
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(
        names, sorted,
        "imports should be emitted in sorted order so the section does not \
         depend on the traversal that discovered them"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A throwaway project with a `stdlib/` of modules, like `imports.rs` uses.
struct Project {
    dir: PathBuf,
}

impl Project {
    fn new(name: &str) -> Project {
        let dir = std::env::temp_dir().join(format!("astrixa_determinism_{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("stdlib")).expect("create the project");
        Project { dir }
    }

    fn module(&self, name: &str, source: &str) {
        std::fs::write(self.dir.join("stdlib").join(format!("{name}.ax")), source)
            .expect("write the module");
    }

    fn path(&self) -> &PathBuf {
        &self.dir
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The type error a program produces, as one string.
fn type_error(project: &Project, source: &str) -> String {
    let file = project.path().join("app.ax");
    std::fs::write(&file, source).expect("write the program");
    match compile_to_wat_with_search_paths(source, file.to_str(), &[project.path().join("stdlib")])
    {
        Err(astrixa::pipeline::CompileError_::Type(errors)) => errors
            .iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n"),
        Err(astrixa::pipeline::CompileError_::Parse(error)) => error.to_string(),
        Err(astrixa::pipeline::CompileError_::Lowering(error)) => error.to_string(),
        Err(astrixa::pipeline::CompileError_::Codegen(error)) => error.to_string(),
        Ok(_) => panic!("the fixture should not compile:\n{source}"),
    }
}

const ALPHA: &str = "struct Pair {\n  a: int\n}\nexport fn shared() -> int {\n  return 1\n}\n";
const BETA: &str = "struct Pair {\n  b: int\n}\nexport fn shared() -> int {\n  return 2\n}\n";

#[test]
fn a_duplicate_struct_name_reports_the_same_candidates_in_the_same_order() {
    // Two modules export `Pair`. The conflict message lists the qualified
    // candidates, and that list was built by iterating a `HashMap` of
    // modules — seeded per process, so the two names could swap between
    // otherwise identical compilations. Sorted, they cannot: whichever order
    // the program writes its imports in, the message reads the same.
    let project = Project::new("struct_overlap");
    project.module("alpha", ALPHA);
    project.module("beta", BETA);

    let program =
        "import \"alpha\"\nimport \"beta\"\nfn main {\n  let p: Pair = Pair { a: 1 }\n  println(p.a)\n}\n";
    let reversed =
        "import \"beta\"\nimport \"alpha\"\nfn main {\n  let p: Pair = Pair { a: 1 }\n  println(p.a)\n}\n";

    let forward = type_error(&project, program);
    let backward = type_error(&project, reversed);

    assert!(
        forward.contains("a struct exported by more than one imported module"),
        "the conflict should be named: {forward}"
    );
    assert!(
        forward.contains("alpha.Pair") && forward.contains("beta.Pair"),
        "both candidates should be listed: {forward}"
    );
    assert_eq!(
        forward, backward,
        "the message must not depend on the order the imports are written in"
    );
    assert!(
        forward.contains("alpha.Pair, beta.Pair"),
        "candidates should be listed in sorted order: {forward}"
    );
}

#[test]
fn a_duplicate_function_name_reports_the_modules_in_import_order() {
    // The same overlap for functions, where the order is the order the
    // program wrote its imports — a source-order answer, and deterministic
    // because it comes from a `Vec`, not a hash map. Pinned so a future
    // "stabilise everything" sweep does not silently switch this one to
    // sorted and change what the message means.
    let project = Project::new("fn_overlap");
    project.module("alpha", ALPHA);
    project.module("beta", BETA);

    let program = "import \"alpha\"\nimport \"beta\"\nfn main {\n  println(shared())\n}\n";
    let error = type_error(&project, program);

    assert!(
        error.contains("'shared' is exported by more than one imported module"),
        "the conflict should be named: {error}"
    );
    assert!(
        error.contains("alpha.shared, beta.shared"),
        "candidates should follow the import statements: {error}"
    );

    let reversed_program = "import \"beta\"\nimport \"alpha\"\nfn main {\n  println(shared())\n}\n";
    let reversed = type_error(&project, reversed_program);
    assert!(
        reversed.contains("beta.shared, alpha.shared"),
        "reversing the imports should reverse the candidates: {reversed}"
    );
}

#[test]
fn the_module_list_is_reported_in_sorted_order() {
    // The pipeline returns the loader's `HashMap` keys as metadata. Hash order
    // is per-process, so callers comparing lists — or printing them — would
    // see different orders for the same program. Sorted, the list depends only
    // on which modules were loaded, not on when their hashes happened to land.
    let project = Project::new("module_list");
    project.module("alpha", ALPHA);
    project.module("beta", BETA);

    let compile = |source: &str| -> Vec<String> {
        let file = project.path().join("app.ax");
        std::fs::write(&file, source).expect("write the program");
        let (_, files) = compile_to_wat_with_search_paths(
            source,
            file.to_str(),
            &[project.path().join("stdlib")],
        )
        .expect("both modules exist and the program compiles");
        files
    };

    // A program that imports both modules and touches neither overlap, so it
    // compiles and the returned module list is what is under test.
    let quiet = "import \"alpha\"\nimport \"beta\"\nfn main {\n  println(1)\n}\n";
    let files = compile(quiet);

    assert_eq!(
        files,
        vec!["alpha".to_string(), "beta".to_string()],
        "modules should be reported in sorted order"
    );

    // Whichever order they are imported in, the reported list is the same.
    let quiet_reversed = "import \"beta\"\nimport \"alpha\"\nfn main {\n  println(1)\n}\n";
    let files_reversed = compile(quiet_reversed);
    assert_eq!(
        files, files_reversed,
        "the module list must not depend on import statement order"
    );
}
