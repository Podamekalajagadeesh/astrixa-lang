//! The compilation pipeline, as a single reusable entry point.
//!
//! Every consumer - the `astrixa` binary, the LSP, and the integration tests -
//! needs the same sequence, so it lives here rather than being reimplemented.
//! Keeping one definition also means a stage cannot be silently skipped by one
//! caller and applied by another.

use crate::codegen::wasm::generate_wasm_module;
use crate::error::CompileError;
use crate::lexer::Lexer;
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
                let joined = errors
                    .iter()
                    .map(|e| e.to_string())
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
    let lexer = Lexer::new(source);
    let mut parser = Parser::new(lexer, file.map(|f| f.to_string()));
    let ast = parser.parse()?;

    let mut checker = TypeChecker::new(file.map(|f| f.to_string()));
    if let Err(errors) = checker.check(&ast) {
        return Err(CompileError_::Type(errors));
    }

    // The symbol table lets lowering choose between the string and integer
    // host imports for `print`/`println`.
    let ir = lower_with_types(&ast, checker.type_env());
    let optimized = optimize_module(&ir);
    Ok(generate_wasm_module(&optimized))
}
