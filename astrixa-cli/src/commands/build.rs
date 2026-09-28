// STEP 50: Build Command

use crate::config::{find_project_root, Config};
use colored::*;
use std::fs;
use std::path::PathBuf;

pub fn build_project(release: bool, output: Option<&String>) -> Result<(), String> {
    let root = find_project_root()?;
    let config = Config::load(root.join("astrixa.toml"))?;

    let mode = if release { "release" } else { "debug" };
    println!(
        "{} {} {} ({})",
        "Compiling".green().bold(),
        config.package.name,
        config.package.version.dimmed(),
        mode.cyan()
    );

    // Find main source file
    let main_file = root.join("src/main.ax");
    if !main_file.exists() {
        return Err("src/main.ax not found".to_string());
    }

    // Create build directory
    let build_dir = root.join("build");
    fs::create_dir_all(&build_dir)
        .map_err(|e| format!("Failed to create build directory: {}", e))?;

    // Determine output path
    let output_path = if let Some(out) = output {
        PathBuf::from(out)
    } else {
        build_dir.join(format!("{}.wat", config.package.name))
    };

    println!("   {} src/main.ax", "Parsing".cyan());

    // Call the ASTRIXA compiler
    let compiler_result = compile_file(&main_file, &output_path, release)?;

    println!(
        "   {} {} ({} functions)",
        "Compiled".green(),
        output_path.display(),
        compiler_result.function_count
    );
    println!(
        "   {} Use 'astrixa run' to execute the workflow or run it with Node.js",
        "Next".cyan()
    );

    if release {
        println!("   {} Applied optimizations", "Optimized".yellow());
    }

    println!();
    println!(
        "{} {} in {:.2}s",
        "Finished".green().bold(),
        mode,
        compiler_result.duration
    );

    Ok(())
}

pub fn check_project() -> Result<(), String> {
    let root = find_project_root()?;
    let config = Config::load(root.join("astrixa.toml"))?;

    println!("{} {}", "Checking".green().bold(), config.package.name);

    let main_file = root.join("src/main.ax");
    if !main_file.exists() {
        return Err("src/main.ax not found".to_string());
    }

    // Parse and type-check without building
    check_file(&main_file)?;

    println!();
    println!("{}", "✅ No errors found".green().bold());

    Ok(())
}

pub fn clean_project() -> Result<(), String> {
    let root = find_project_root()?;
    let build_dir = root.join("build");

    if build_dir.exists() {
        println!("{} build artifacts", "Removing".yellow());
        fs::remove_dir_all(&build_dir)
            .map_err(|e| format!("Failed to remove build directory: {}", e))?;
        println!("{}", "✅ Build artifacts removed".green());
    } else {
        println!("{}", "Nothing to clean".dimmed());
    }

    Ok(())
}

struct CompileResult {
    function_count: usize,
    duration: f64,
}

/// Compile one file to WAT.
///
/// `_optimize` is unused on purpose. The compiler's pipeline runs its
/// optimisation passes unconditionally, so there is nothing for `--release` to
/// turn on; the flag stays on the command so the CLI surface is unchanged, and
/// this note records why it currently makes no difference.
fn compile_file(
    input: &PathBuf,
    output: &PathBuf,
    _optimize: bool,
) -> Result<CompileResult, String> {
    use std::time::Instant;

    let start = Instant::now();

    // Read source file
    let source =
        fs::read_to_string(input).map_err(|e| format!("Failed to read source file: {}", e))?;

    // One entry point for the whole pipeline.
    //
    // This used to reassemble the stages by hand and called the *untyped*
    // `lowering::lower`, which assumes every `print`/`println` argument is text.
    // So `println(score)` where `score` is an Int lowered to a two-argument
    // string import with one value on the stack, and the build wrote a module
    // that failed WebAssembly validation at instantiation - after reporting
    // success. `astrixa::pipeline::compile_to_wat` is the same sequence with the
    // type information attached, and it is the one the `astrixa` binary uses, so
    // the two cannot drift again.
    let wat = astrixa::pipeline::compile_to_wat(&source, Some(&input.display().to_string()))
        .map_err(|e| e.to_string())?;

    // Count the module's function definitions. Matching the bare text `(func `
    // would also match the `(func $name ...)` inside an import and inside an
    // export, which reported three times the real number.
    let function_count = wat
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            // A definition line starts with `(func $`; an import or an export
            // line starts with `(import` or `(export` instead.
            line.starts_with("(func $") && !line.contains("(export")
        })
        .count();

    // Write output
    fs::write(output, wat).map_err(|e| format!("Failed to write output file: {}", e))?;

    let duration = start.elapsed().as_secs_f64();

    Ok(CompileResult {
        function_count,
        duration,
    })
}

fn check_file(input: &PathBuf) -> Result<(), String> {
    // Read source file
    let source =
        fs::read_to_string(input).map_err(|e| format!("Failed to read source file: {}", e))?;

    // `check` runs the same pipeline `build` does and stops at the codegen
    // result, rather than reimplementing parse and type check. The two sharing a
    // path is the point: a `check` that passes and a `build` that emits an
    // invalid module is the worst combination, and it is what the hand-rolled
    // version produced.
    astrixa::pipeline::compile_to_wat(&source, Some(&input.display().to_string()))
        .map_err(|e| e.to_string())?;

    println!("   {} Syntax and types", "Checked".green());

    Ok(())
}
