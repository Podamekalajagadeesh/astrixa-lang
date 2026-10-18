//! The compilation pipeline, as a single reusable entry point.
//!
//! Every consumer - the `astrixa` binary, the LSP, and the integration tests -
//! needs the same sequence, so it lives here rather than being reimplemented.
//! Keeping one definition also means a stage cannot be silently skipped by one
//! caller and applied by another.

use crate::codegen::wasm::generate_wasm_module;
use crate::error::CompileError;
use crate::lexer::Lexer;
use crate::loader::ModuleLoader;
use crate::lowering::lower_with_types;
use crate::opt::optimize_module;
use crate::parser::Parser;
use crate::typechecker::TypeChecker;

/// A failed compilation. Parse failures are a single error; type failures are
/// a batch, because the checker reports every problem it finds.
#[derive(Debug, Clone)]
pub enum CompileError_ {
    Parse(CompileError),
    Type(Vec<CompileError>),
}

impl std::fmt::Display for CompileError_ {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError_::Parse(e) => write!(f, "{e}"),
            CompileError_::Type(errors) => {
                // Grouped, so twelve copies of two messages read as two errors
                // with the lines named rather than as twelve lines of output.
                //
                // The grouping adds a continuation to a *repeated* message and
                // changes nothing for a message that occurs once, so a program
                // with one error prints exactly what it printed before.
                let joined = crate::error::group_by_message(errors)
                    .iter()
                    .map(|group| {
                        let mut text = group.first.to_string();
                        text.push_str(&group.continuation());
                        text
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                write!(f, "{joined}")
            }
        }
    }
}

impl From<CompileError> for CompileError_ {
    fn from(e: CompileError) -> Self {
        CompileError_::Parse(e)
    }
}

/// Run source through the full pipeline and return generated WAT.
///
/// `file` is only used to label diagnostics; it does not need to exist.
pub fn compile_to_wat(source: &str, file: Option<&str>) -> Result<String, CompileError_> {
    let (wat, _) = compile_to_wat_with_search_paths(source, file, &[])?;
    Ok(wat)
}

/// As [`compile_to_wat`], and also report where each imported module was found.
///
/// `extra_search_paths` are tried after the working directory and `./stdlib`, so
/// a caller - a test, or a project with its own `modules/` directory - can put a
/// module somewhere specific without the loader guessing.
pub fn compile_to_wat_with_search_paths(
    source: &str,
    file: Option<&str>,
    extra_search_paths: &[std::path::PathBuf],
) -> Result<(String, Vec<String>), CompileError_> {
    let lexer = Lexer::new(source);
    let mut parser = Parser::new(lexer, file.map(|f| f.to_string()));
    let ast = parser.parse()?;

    // `import` is resolved before type checking, so an imported function is
    // registered and inferred like any other. Resolving afterwards would mean
    // type checking a call whose target does not exist yet.
    let mut loader = ModuleLoader::new();

    // A module next to the source file, and in a `stdlib/` beside it or above
    // it. `import` resolves relative to the file being compiled, not to the
    // shell's working directory: `astrixa src/app.ax` from the project root and
    // `astrixa ../src/app.ax` from elsewhere have to find the same modules.
    //
    // The ancestors are walked because a project's layout puts its modules at the
    // root while the program sits in `src/`, and relying on the working
    // directory meant the same program resolved differently depending on where
    // the command was run from.
    if let Some(file) = file {
        let mut dir = std::path::Path::new(file).parent();
        let mut hops = 0;
        while let Some(candidate) = dir {
            if !candidate.as_os_str().is_empty() {
                loader.add_search_path_first(candidate.to_path_buf());

                let stdlib = candidate.join("stdlib");
                if stdlib.is_dir() {
                    loader.add_search_path_first(stdlib);
                }
            }
            // A few levels is enough for `src/app.ax`; going to the filesystem
            // root would start picking up unrelated directories.
            hops += 1;
            if hops >= 4 {
                break;
            }
            dir = candidate.parent();
        }
    }

    for path in extra_search_paths {
        loader.add_search_path(path.clone());
    }
    let imports = loader.resolve_imports(&ast).map_err(CompileError_::Parse)?;
    // Sorted, not hash order: the loader keeps modules in a `HashMap`, and its
    // key order is seeded per process, so two compilations of the same source
    // would report the same modules in different orders.
    let mut imported_files = loader.get_all_modules().keys().cloned().collect::<Vec<_>>();
    imported_files.sort();

    // A call to an imported function is written without the module name, so it
    // is qualified here - after the imports are known and before anything reads
    // the names. Done on the program only: an imported function's body is already
    // written in terms of names the loader has arranged.
    let ast =
        crate::loader::qualify_imported_calls(&ast, &imports).map_err(CompileError_::Parse)?;

    // Imported functions go in ahead of the program's own, so a module is
    // checked before the code that calls it.
    let mut program = imports.functions.clone();
    program.extend(ast.iter().cloned());

    let mut checker = TypeChecker::new(file.map(|f| f.to_string()));
    checker.set_private_imports(imports.private);
    if let Err(errors) = checker.check(&program) {
        return Err(CompileError_::Type(errors));
    }

    // The symbol table lets lowering choose between the string and integer
    // host imports for `print`/`println`.
    let ir = lower_with_types(&program, checker.type_env());
    let optimized = optimize_module(&ir);
    Ok((generate_wasm_module(&optimized), imported_files))
}
