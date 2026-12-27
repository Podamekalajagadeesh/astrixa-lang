// STEP 49: Module compilation entry point
// This tool compiles ASTRIXA programs with module support

use std::env;
use std::fs;
use std::path::PathBuf;

use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::ast;
use astrixa::codegen::wasm::generate_wasm_module_with_options;
use astrixa::diagnostics::display_error;
use astrixa::lexer::Lexer;
use astrixa::loader::ModuleLoader;
use astrixa::lowering::lower_with_types_and_options;
use astrixa::opt::optimize_module;
use astrixa::parser::Parser;

fn usage(prog: &str) -> String {
    format!("Usage: {} <input.ax> [output.wat|output.wasm] [--output <path>] [--abi v0|v1] [--emit-wasm]", prog)
}

fn parse_abi_value(value: &str, prog: &str) -> AbiTarget {
    match value {
        "v0" => AbiTarget::V0,
        "v1" => AbiTarget::V1,
        other => {
            eprintln!("❌ Unknown ABI target '{}'. Expected 'v0' or 'v1'.", other);
            eprintln!("{}", usage(prog));
            std::process::exit(2);
        }
    }
}

fn parse_cli_args(args: &[String]) -> (AbiTarget, bool, Option<String>) {
    let prog = args
        .first()
        .map(String::as_str)
        .unwrap_or("compile_modules");
    let mut abi_target: Option<AbiTarget> = None;
    let mut emit_wasm = false;
    let mut output_file: Option<String> = None;
    let mut positional_output: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--emit-wasm" {
            emit_wasm = true;
            i += 1;
        } else if arg == "--output" {
            let value = args.get(i + 1).unwrap_or_else(|| {
                eprintln!("❌ Missing value for --output");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            });
            if value.starts_with("--") {
                eprintln!("❌ Missing value for --output");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            if output_file.is_some() || positional_output.is_some() {
                eprintln!("❌ Duplicate output argument");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            output_file = Some(value.clone());
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--output=") {
            if v.is_empty() {
                eprintln!("❌ Missing value for --output");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            if output_file.is_some() || positional_output.is_some() {
                eprintln!("❌ Duplicate output argument");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            output_file = Some(v.to_string());
            i += 1;
        } else if arg == "--abi" {
            let value = args.get(i + 1).unwrap_or_else(|| {
                eprintln!("❌ Missing value for --abi. Expected 'v0' or 'v1'.");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            });
            if value.starts_with("--") {
                eprintln!("❌ Missing value for --abi. Expected 'v0' or 'v1'.");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            if abi_target.is_some() {
                eprintln!("❌ Duplicate --abi argument");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            abi_target = Some(parse_abi_value(value, prog));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--abi=") {
            if v.is_empty() {
                eprintln!("❌ Missing value for --abi. Expected 'v0' or 'v1'.");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            if abi_target.is_some() {
                eprintln!("❌ Duplicate --abi argument");
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            abi_target = Some(parse_abi_value(v, prog));
            i += 1;
        } else if arg.starts_with('-') {
            eprintln!("❌ Unknown argument '{}'", arg);
            eprintln!("{}", usage(prog));
            std::process::exit(2);
        } else {
            if positional_output.is_some() || output_file.is_some() {
                eprintln!("❌ Unexpected positional argument '{}'", arg);
                eprintln!("{}", usage(prog));
                std::process::exit(2);
            }
            positional_output = Some(arg.clone());
            i += 1;
        }
    }
    (
        abi_target.unwrap_or(AbiTarget::V0),
        emit_wasm,
        output_file.or(positional_output),
    )
}

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        eprintln!("{}", usage(&args[0]));
        eprintln!("\nCompiles ASTRIXA source with module support");
        std::process::exit(1);
    }

    let input_file = &args[1];
    let (abi_target, emit_wasm_flag, output_override) = parse_cli_args(&args);
    let options = CompileOptions::with_abi_target(abi_target);
    let output_file = output_override.unwrap_or_else(|| {
        let path = PathBuf::from(input_file);
        path.with_extension(if emit_wasm_flag { "wasm" } else { "wat" })
            .to_string_lossy()
            .to_string()
    });

    println!("🚀 ASTRIXA Compiler (STEP 49 - Module System)");
    println!("📄 Input: {}", input_file);
    println!("📦 Output: {}", output_file);
    println!();

    let emit_wasm = emit_wasm_flag || output_file.ends_with(".wasm");
    match compile_with_modules(input_file, &output_file, options, emit_wasm) {
        Ok(()) => {
            println!("✅ Compilation successful!");
            println!("💾 Output written to: {}", output_file);
        }
        Err(e) => {
            eprintln!("❌ Compilation failed:");
            eprintln!("{}", e);
            std::process::exit(1);
        }
    }
}

fn compile_with_modules(
    input_file: &str,
    output_file: &str,
    options: CompileOptions,
    emit_wasm: bool,
) -> Result<(), String> {
    // Initialize module loader
    let mut loader = ModuleLoader::new();

    // Add current directory to search paths
    let input_path = PathBuf::from(input_file);
    if let Some(parent) = input_path.parent() {
        loader.add_search_path(parent.to_path_buf());
    }

    // Load the main module
    let source =
        fs::read_to_string(input_file).map_err(|e| format!("Failed to read input file: {}", e))?;

    println!("📖 Parsing main module...");
    let lexer = Lexer::new(&source);
    let mut parser = Parser::new(lexer, Some(input_file.to_string()));

    let main_ast = parser.parse().map_err(|e| {
        display_error(e);
        "Parse error".to_string()
    })?;

    println!("✅ Main module parsed ({} top-level items)", main_ast.len());

    // Extract imports and load imported modules
    let mut all_modules = vec![main_ast.clone()];
    let mut imported_modules = Vec::new();

    for stmt in &main_ast {
        if let ast::StmtKind::Import(module_name) = &stmt.kind {
            println!("📦 Loading module: {}", module_name);

            // The import's own span, so a module that cannot be loaded is
            // reported at the line that asked for it rather than at line 0.
            let module = loader.load_module(module_name, stmt.span).map_err(|e| {
                display_error(e.clone());
                format!("Failed to load module '{}'", module_name)
            })?;

            println!(
                "  ✅ Module '{}' loaded ({} items)",
                module_name,
                module.statements.len()
            );

            // Store imported module's statements
            imported_modules.push(module.statements.clone());
        }
    }

    // Combine all modules into one compilation unit
    // First, add all imported modules (so their functions are defined first)
    for module_stmts in &imported_modules {
        all_modules.push(module_stmts.clone());
    }

    // Flatten all statements from all modules
    let mut combined_ast = Vec::new();
    for module_stmts in all_modules {
        for stmt in module_stmts {
            // Skip import statements (already processed)
            if !matches!(stmt.kind, ast::StmtKind::Import(_)) {
                combined_ast.push(stmt);
            }
        }
    }

    println!();
    println!("🔄 Lowering to IR...");
    let mut checker = astrixa::typechecker::TypeChecker::new_with_abi_target(
        Some(input_file.to_string()),
        options.abi_target,
    );
    checker.check(&combined_ast).map_err(|errs| {
        errs.into_iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let ir_module = lower_with_types_and_options(&combined_ast, checker.type_env(), options)
        .map_err(|e| e.to_string())?;
    println!("  ✅ {} functions in IR", ir_module.functions.len());
    for func in &ir_module.functions {
        println!(
            "    - {} ({} instructions)",
            func.name,
            func.instructions.len()
        );
    }

    println!();
    println!("⚡ Optimizing IR...");
    let optimized = optimize_module(&ir_module);

    // Count optimizations
    let original_instrs: usize = ir_module
        .functions
        .iter()
        .map(|f| f.instructions.len())
        .sum();
    let optimized_instrs: usize = optimized
        .functions
        .iter()
        .map(|f| f.instructions.len())
        .sum();

    if original_instrs > optimized_instrs {
        println!(
            "  ✅ Removed {} instructions",
            original_instrs - optimized_instrs
        );
    } else {
        println!("  ✅ No optimizations applied");
    }

    println!();
    println!("🎯 Generating WASM...");
    let wat_code = generate_wasm_module_with_options(&optimized, options);
    let wat_code = astrixa::codegen::string_helpers::inject_string_helpers(wat_code, &optimized);

    if emit_wasm {
        let bytes = astrixa::pipeline::assemble_wasm_bytes(&wat_code, options)
            .map_err(|e| e.to_string())?;
        fs::write(output_file, bytes).map_err(|e| format!("Failed to write output file: {}", e))?;
    } else {
        fs::write(output_file, wat_code)
            .map_err(|e| format!("Failed to write output file: {}", e))?;
    }

    Ok(())
}
