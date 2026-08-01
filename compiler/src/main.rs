use std::env;
use std::fs;

mod lexer;
mod parser;
mod token;
mod ast;
mod types;
mod typechecker;
mod error;
mod diagnostics;
mod ir;
mod lowering;
mod opt;
mod codegen;
mod stdlib;
mod loader;  // STEP 49: Module loader

use lexer::Lexer;
use parser::Parser;
use typechecker::TypeChecker;
use lowering::lower;
use opt::optimize_module;
use codegen::wasm;

<<<<<<< HEAD
fn compile_source(source: &str, input_file: Option<String>, output_file: Option<String>) -> Result<String, String> {
    let lexer = Lexer::new(source);
    let mut parser = Parser::new(lexer);

    match parser.parse() {
        Ok(ast) => {
            let mut checker = TypeChecker::new();
=======
fn main() {
    let args: Vec<String> = env::args().collect();
    
    let (source, input_file) = if args.len() > 1 {
        // Read from file if provided
        match fs::read_to_string(&args[1]) {
            Ok(content) => (content, Some(args[1].clone())),
            Err(e) => {
                eprintln!("Error reading file '{}': {}", args[1], e);
                std::process::exit(1);
            }
        }
    } else {
        // Default hardcoded example
        (r#"
        fn greet {
        }
    "#.to_string(), None)
    };

    let lexer = Lexer::new(&source);
    let mut parser = Parser::new(lexer, input_file.clone());

    match parser.parse() {
        Ok(ast) => {
            println!("✅ Parsing successful");
            println!("AST: {:#?}", ast);

            let mut checker = TypeChecker::new(input_file.clone());
>>>>>>> b74b969 (lis)
            match checker.check(&ast) {
                Ok(()) => {
                    let ir = lower(&ast);
                    let optimized_ir = optimize_module(&ir);
                    let wasm_module = wasm::generate_wasm_module(&optimized_ir);

                    if let Some(input) = input_file {
                        let output = output_file.unwrap_or_else(|| default_output_path(&input));
                        match fs::write(&output, &wasm_module) {
                            Ok(_) => {}
                            Err(e) => {
                                return Err(format!("Error writing output file: {}", e));
                            }
                        }
                    }

                    Ok(wasm_module)
                }
<<<<<<< HEAD
                Err(errors) => Err(errors.join("\n")),
            }
        }
        Err(err) => Err(err.to_string()),
    }
}

fn parse_cli_args(args: &[String]) -> Result<CliOptions, String> {
    let mut options = CliOptions {
        input_path: None,
        output_path: None,
        print_version: false,
        print_help: false,
    };

    let mut iter = args.iter().skip(1).peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--version" => options.print_version = true,
            "--help" | "-h" => options.print_help = true,
            "--output" | "-o" => {
                let value = iter.next().ok_or_else(|| "Missing value for --output".to_string())?;
                options.output_path = Some(value.clone());
            }
            _ if arg.starts_with('-') => {
                return Err(format!("Unknown option: {}", arg));
            }
            _ => {
                if options.input_path.is_some() {
                    return Err(format!("Unexpected argument: {}", arg));
                }
                options.input_path = Some(arg.clone());
            }
        }
    }

    Ok(options)
}

fn print_help() {
    println!("Usage: astrixa [options] [input.ax]");
    println!();
    println!("Options:");
    println!("  -o, --output <path>  Write the generated WAT to the specified file");
    println!("  -h, --help           Show this help message");
    println!("      --version        Print version information");
}

fn default_output_path(input_path: &str) -> String {
    let path = input_path.strip_suffix(".ax").unwrap_or(input_path);
    format!("{}.wat", path)
}

#[derive(Debug, PartialEq, Eq)]
struct CliOptions {
    input_path: Option<String>,
    output_path: Option<String>,
    print_version: bool,
    print_help: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_version_flag() {
        let args = vec!["astrixa".to_string(), "--version".to_string()];
        let options = parse_cli_args(&args).expect("should parse version flag");

        assert!(options.print_version);
        assert!(!options.print_help);
        assert!(options.input_path.is_none());
    }

    #[test]
    fn uses_wat_extension_for_ax_inputs() {
        let output_path = default_output_path("/tmp/example.ax");
        assert_eq!(output_path, "/tmp/example.wat");
    }

    #[test]
    fn compiles_ai_transaction_approval_example() {
        let source = fs::read_to_string("../examples/ai_transaction_approval.ax")
            .expect("example source should be readable");

        let output = compile_source(&source, None, None).expect("example should compile");

        assert!(output.contains("Decision: APPROVE"));
        assert!(output.contains("Decision: REJECT"));
    }

    #[test]
    fn writes_example_wat_output() {
        let source = fs::read_to_string("../examples/ai_transaction_approval.ax")
            .expect("example source should be readable");

        let mut temp_path = std::env::temp_dir();
        temp_path.push("astrixa_example_test.ax");
        let input_path = temp_path.to_string_lossy().to_string();
        let output_path = input_path.replace(".ax", ".wat");

        let wasm = compile_source(&source, Some(input_path.clone()), None).expect("should compile and write output");

        assert!(wasm.contains("Decision: APPROVE"));
        assert!(wasm.contains("Decision: REJECT"));
        assert!(fs::metadata(&output_path).is_ok(), "WAT output file should exist");

        let file_contents = fs::read_to_string(&output_path).expect("read generated WAT");
        assert!(file_contents.contains("Decision: APPROVE"));
        assert!(file_contents.contains("Decision: REJECT"));

        let _ = fs::remove_file(&output_path);
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();

    match parse_cli_args(&args) {
        Ok(options) => {
            if options.print_version {
                println!("astrixa {}", env!("CARGO_PKG_VERSION"));
                return;
            }

            if options.print_help {
                print_help();
                return;
            }

            let (source, input_file, output_file) = if let Some(path) = options.input_path {
                match fs::read_to_string(&path) {
                    Ok(content) => (content, Some(path.clone()), options.output_path.clone()),
                    Err(e) => {
                        eprintln!("Error reading file '{}': {}", path, e);
                        std::process::exit(1);
=======
                Err(errors) => {
                    println!("❌ Type check failed:");
                    for error in errors {
                        println!("{}", error);
>>>>>>> b74b969 (lis)
                    }
                }
            } else {
                (
                    r#"
                    fn greet {
                    }
                "#.to_string(),
                    None,
                    options.output_path.clone(),
                )
            };

            match compile_source(&source, input_file.clone(), output_file.clone()) {
                Ok(wasm_module) => {
                    println!("✅ Parsing successful");
                    println!("✅ Type check passed");
                    println!("\n🧬 WASM Code Generation:");
                    println!("  Generated WebAssembly (WAT format) for the current Astrixa workflow.\n");
                    println!("{}", wasm_module);
                    if let Some(path) = &input_file {
                        let output_path = output_file.clone().unwrap_or_else(|| default_output_path(path));
                        println!("\n💾 WAT output saved to: {}", output_path);
                        println!("💡 Run it with: node runtime/run.js {}", output_path);
                    }
                }
                Err(err) => {
                    eprintln!("{}", err);
                    std::process::exit(1);
                }
            }
        }
        Err(err) => {
            eprintln!("{}", err);
            print_help();
            std::process::exit(1);
        }
    }
}
