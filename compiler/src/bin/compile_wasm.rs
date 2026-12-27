//! ASTRIXA WASM Compiler - Compiles Astrixa source to WebAssembly
use std::env;
use std::fs;
use std::process;

// We'll include these modules to build a standalone compiler
use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::codegen::wasm;
use astrixa::lexer::Lexer;
use astrixa::lowering::lower_with_types_and_options;
use astrixa::opt::optimize_module;
use astrixa::parser::Parser;
use astrixa::typechecker::TypeChecker;

fn usage(prog: &str) -> String {
    format!(
        "Usage: {} <source_file> [--output output.wat|output.wasm] [--abi v0|v1] [--emit-wasm]",
        prog
    )
}

fn parse_abi_value(value: &str, prog: &str) -> AbiTarget {
    match value {
        "v0" => AbiTarget::V0,
        "v1" => AbiTarget::V1,
        other => {
            eprintln!("❌ Unknown ABI target '{}'. Expected 'v0' or 'v1'.", other);
            eprintln!("{}", usage(prog));
            process::exit(2);
        }
    }
}

fn parse_cli_args(args: &[String]) -> (AbiTarget, bool, Option<String>) {
    let prog = args.first().map(String::as_str).unwrap_or("compile_wasm");
    let mut abi_target: Option<AbiTarget> = None;
    let mut emit_wasm = false;
    let mut output_file: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--emit-wasm" {
            emit_wasm = true;
            i += 1;
        } else if arg == "--output" {
            let value = args.get(i + 1).ok_or(()).unwrap_or_else(|_| {
                eprintln!("❌ Missing value for --output");
                eprintln!("{}", usage(prog));
                process::exit(2);
            });
            if value.starts_with("--") {
                eprintln!("❌ Missing value for --output");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            if output_file.is_some() {
                eprintln!("❌ Duplicate --output argument");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            output_file = Some(value.clone());
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--output=") {
            if v.is_empty() {
                eprintln!("❌ Missing value for --output");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            if output_file.is_some() {
                eprintln!("❌ Duplicate --output argument");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            output_file = Some(v.to_string());
            i += 1;
        } else if arg == "--abi" {
            let value = args.get(i + 1).unwrap_or_else(|| {
                eprintln!("❌ Missing value for --abi. Expected 'v0' or 'v1'.");
                eprintln!("{}", usage(prog));
                process::exit(2);
            });
            if value.starts_with("--") {
                eprintln!("❌ Missing value for --abi. Expected 'v0' or 'v1'.");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            if abi_target.is_some() {
                eprintln!("❌ Duplicate --abi argument");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            abi_target = Some(parse_abi_value(value, prog));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--abi=") {
            if v.is_empty() {
                eprintln!("❌ Missing value for --abi. Expected 'v0' or 'v1'.");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            if abi_target.is_some() {
                eprintln!("❌ Duplicate --abi argument");
                eprintln!("{}", usage(prog));
                process::exit(2);
            }
            abi_target = Some(parse_abi_value(v, prog));
            i += 1;
        } else if arg.starts_with('-') {
            eprintln!("❌ Unknown argument '{}'", arg);
            eprintln!("{}", usage(prog));
            process::exit(2);
        } else {
            eprintln!("❌ Unexpected positional argument '{}'", arg);
            eprintln!("{}", usage(prog));
            process::exit(2);
        }
    }
    (abi_target.unwrap_or(AbiTarget::V0), emit_wasm, output_file)
}

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        eprintln!("{}", usage(&args[0]));
        process::exit(1);
    }

    let source_file = &args[1];
    let (abi_target, emit_wasm_flag, output_override) = parse_cli_args(&args);
    let output_file = output_override.unwrap_or_else(|| {
        source_file.replace(".ax", if emit_wasm_flag { ".wasm" } else { ".wat" })
    });
    let options = CompileOptions::with_abi_target(abi_target);
    let emit_wasm = emit_wasm_flag || output_file.ends_with(".wasm");

    // Read source file
    let source = match fs::read_to_string(source_file) {
        Ok(content) => content,
        Err(e) => {
            eprintln!("❌ Error reading file '{}': {}", source_file, e);
            process::exit(1);
        }
    };

    // Parsing (which includes lexing)
    println!("📝 Lexing and parsing...");
    let lexer = Lexer::new(&source);
    let mut parser = Parser::new(lexer, Some("input".to_string()));
    let ast = match parser.parse() {
        Ok(a) => {
            println!("✅ Parsing successful");
            a
        }
        Err(e) => {
            eprintln!("❌ Parser error: {:?}", e);
            process::exit(1);
        }
    };

    // Type checking
    println!("🔎 Type checking...");
    let mut checker =
        TypeChecker::new_with_abi_target(Some("input".to_string()), options.abi_target);
    match checker.check(&ast) {
        Ok(()) => {
            println!("✅ Type check passed");
        }
        Err(errors) => {
            eprintln!("❌ Type check failed:");
            for error in errors {
                eprintln!("  - {}", error);
            }
            process::exit(1);
        }
    }

    // Lowering (AST → IR)
    println!(
        "📊 Lowering AST to IR (ABI: {})...",
        options.abi_target.as_str()
    );
    let ir = match lower_with_types_and_options(&ast, checker.type_env(), options) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("❌ Lowering error: {}", e);
            process::exit(1);
        }
    };
    println!("✅ Lowering successful ({} functions)", ir.functions.len());
    for func in &ir.functions {
        println!(
            "  - {} ({} instructions, {} params, {} locals)",
            func.name,
            func.instructions.len(),
            func.param_count,
            func.local_count
        );
    }

    // Optimization
    println!("🚀 Optimizing IR...");
    let optimized_ir = optimize_module(&ir);
    println!("✅ Optimization complete");
    for func in &optimized_ir.functions {
        println!(
            "  - {} ({} instructions)",
            func.name,
            func.instructions.len()
        );
    }

    // Code generation (IR → WAT)
    println!("🧬 Generating WASM/WAT...");
    let wat_module = wasm::generate_wasm_module_with_options(&optimized_ir, options);
    let wat_module =
        astrixa::codegen::string_helpers::inject_string_helpers(wat_module, &optimized_ir);
    println!("✅ WAT generation successful");

    let output_is_wasm = emit_wasm || output_file.ends_with(".wasm");
    let bytes = if output_is_wasm {
        match astrixa::pipeline::assemble_wasm_bytes(&wat_module, options) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("❌ WASM assembly/marker error: {}", e);
                process::exit(1);
            }
        }
    } else {
        Vec::new()
    };

    // Write output file
    let write_result = if output_is_wasm {
        fs::write(&output_file, &bytes)
    } else {
        fs::write(&output_file, &wat_module)
    };
    match write_result {
        Ok(_) => {
            println!("💾 Written to: {}", output_file);
            println!("\n🎉 Compilation successful!");
        }
        Err(e) => {
            eprintln!("❌ Error writing output file '{}': {}", output_file, e);
            process::exit(1);
        }
    }

    // Print module info
    println!("\n📋 Module Info:");
    let size = if output_is_wasm {
        bytes.len()
    } else {
        wat_module.len()
    };
    println!("  Size: {} bytes", size);
    println!(
        "  Format: {}",
        if output_is_wasm {
            "wasm(binary)"
        } else {
            "wat(text)"
        }
    );
    if output_is_wasm && options.abi_target == astrixa::abi::AbiTarget::V1 {
        println!(
            "  ABI marker: astrixa.abi (AXAB1, profile u64_i64_slice_v1_minimal, required [1,6])"
        );
    }
    println!("  Functions: {}", optimized_ir.functions.len());
    for func in &optimized_ir.functions {
        println!(
            "    - {}: {} instructions",
            func.name,
            func.instructions.len()
        );
    }
}
