// STEP 50: Run Command

use super::build;
use crate::config::{find_project_root, Config};
use colored::*;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn run_project(release: bool) -> Result<(), String> {
    let root = find_project_root()?;
    let config = Config::load(root.join("astrixa.toml"))?;

    println!("{} {}", "Running".green().bold(), config.package.name);
    println!();

    // Build the project first
    build::build_project(release, None)?;

    // Determine WASM file path
    let wasm_file = root
        .join("build")
        .join(format!("{}.wat", config.package.name));

    if !wasm_file.exists() {
        return Err("Build artifact not found. Build may have failed.".to_string());
    }

    println!();
    println!("{}", "─".repeat(50).dimmed());
    println!("{}", "Output:".cyan().bold());
    println!(
        "   {} This workflow is the primary Astrixa example for AI-assisted approval logic",
        "Example".cyan()
    );
    println!();

    // Execute the WASM module
    execute_wasm(&wasm_file)?;

    println!();
    println!("{}", "─".repeat(50).dimmed());

    Ok(())
}

fn execute_wasm(wasm_file: &Path) -> Result<(), String> {
    // `wabt` encodes the WebAssembly text the compiler emits, and Node resolves
    // it from the *project*, not from this toolchain. Without this check a
    // project that has not installed it gets a Node stack trace about
    // MODULE_NOT_FOUND from inside a generated file, which says nothing about
    // the fix. Asking Node to resolve it first turns that into one line.
    if !wabt_is_available(wasm_file) {
        return Err(
            "Running a program needs the `wabt` package, and Node cannot find it.\n\
             Install it in this project:\n\n    npm install --save-dev wabt\n\n\
             (Node resolves it from the project directory, so installing it \
             globally is not enough.)"
                .to_string(),
        );
    }

    // The runner is a fixed script: nothing about it varies with the program, so
    // the WAT path is passed as an argument instead of interpolated. That keeps
    // the script readable - every brace in a `format!` has to be doubled, which
    // is exactly the sort of thing that gets one wrong silently - and it leaves
    // no path-escaping question to get wrong on Windows.
    //
    // The host functions read the module's *exported* memory. An earlier version
    // of this built its own `WebAssembly.Memory` and passed it in as an import,
    // but the compiler emits `(memory (export "memory") 1)`: the module does not
    // import memory, so that import was ignored and every read returned zeroes.
    // The program ran, exited cleanly, and printed spaces.
    let js_runner = r#"
const fs = require('fs');

// The `wabt` package exports a factory that resolves asynchronously, because it
// loads a WebAssembly build of itself. Calling it without awaiting yields a
// Promise, so `parseWat` is undefined and every run dies with
// "wabt.parseWat is not a function".
const wabtReady = require('wabt')();

async function run() {
    const watPath = process.argv[2];

    // Filled in once the module is instantiated. The imports have to exist
    // first, so the host functions close over this rather than over a memory
    // they cannot have yet.
    let memory = null;

    function requireMemory() {
        if (!memory) {
            throw new Error('the module did not export a memory');
        }
        return new Uint8Array(memory.buffer);
    }

    function readText(ptr, len) {
        return new TextDecoder().decode(requireMemory().subarray(ptr, ptr + len));
    }

    // Where the next host-written string goes, as a bump cursor past the end of
    // the program's own data. A fixed offset would let a second builtin call
    // overwrite the first call's result.
    let hostCursor = 0;

    // Hand a string back the way the AI and Web3 builtins do: one pointer to a
    // NUL-terminated buffer, and nothing else.
    function allocHostString(text) {
        const bytes = Buffer.from(text, 'utf-8');
        const needed = bytes.length + 1;
        if (hostCursor === 0) {
            hostCursor = requireMemory().length;
        }
        if (hostCursor + needed > memory.buffer.byteLength) {
            const shortfall = hostCursor + needed - memory.buffer.byteLength;
            memory.grow(Math.ceil(shortfall / 65536));
        }
        const ptr = hostCursor;
        new Uint8Array(memory.buffer, ptr, needed).set(bytes);
        new Uint8Array(memory.buffer, ptr + bytes.length, 1)[0] = 0;
        hostCursor += needed;
        return ptr;
    }

    // A string the host produced is passed as one pointer to a NUL-terminated
    // buffer rather than as a (ptr, len) pair.
    function readCString(ptr) {
        const bytes = requireMemory();
        let end = ptr;
        while (end < bytes.length && bytes[end] !== 0) {
            end += 1;
        }
        return new TextDecoder().decode(bytes.subarray(ptr, end));
    }

    const imports = {
        env: {
            print_str: (ptr, len) => process.stdout.write(readText(ptr, len)),
            println_str: (ptr, len) => console.log(readText(ptr, len)),
            print_int: (value) => process.stdout.write(String(value)),
            println_int: (value) => console.log(String(value)),
            print_cstr: (ptr) => process.stdout.write(readCString(ptr)),
            println_cstr: (ptr) => console.log(readCString(ptr)),
            len: (ptr) => readCString(ptr).length,
            string_eq: (aPtr, aLen, bPtr, bLen) =>
                readText(aPtr, aLen) === readText(bPtr, bLen) ? 1 : 0,
            panic: (ptr, len) => {
                throw new Error('Panic: ' + readText(ptr, len));
            },

            // The AI builtins. These are the local, deterministic answers, and
            // they are what a program built with this runner can see: there is no
            // provider here, so `ai.classify` cannot consult a model. They
            // match the runtimes in `runtime/run.js` so the same program behaves
            // the same way under either. `node runtime/run.js` is the one to use
            // when the answer should come from a real provider.
            ai_generate: (ptr, len) => allocHostString(
                '[AI Generated] Response to: ' + readText(ptr, len)),
            ai_classify: (ptr, len) => {
                const text = readText(ptr, len);
                console.log('[AI Classify] ' + text + ' -> positive');
                return allocHostString('positive');
            },
            ai_embed: (ptr, len) => {
                console.log('[AI Embed] ' + readText(ptr, len));
                return allocHostString('[0.1, 0.2, 0.3, ...]');
            },
        },
    };

    try {
        const wabt = await wabtReady;

        const parsed = wabt.parseWat('module.wat', fs.readFileSync(watPath, 'utf8'));
        const { buffer } = parsed.toBinary({});

        const instantiated = await WebAssembly.instantiate(buffer, imports);
        memory = instantiated.instance.exports.memory;

        const main = instantiated.instance.exports.main;
        if (typeof main !== 'function') {
            console.error('No main function found in ' + watPath);
            process.exit(1);
        }

        const result = main();
        if (result !== undefined) {
            console.log('Program returned: ' + result);
        }
    } catch (error) {
        // An unresolved import names itself in the message, which is far more
        // use than a stack trace when the program uses a host function this
        // runner does not provide.
        // Wasmtime spells an unresolved import `Import #0 "env" "ai_classify"`;
        // older engines used `env=ai_classify`. Accept either.
        const missing =
            /Import #[0-9]+ "env" "([a-z_]+)"|Import #[0-9]+ "env=([a-z_]+)"/.exec(
                String(error && error.message));
        const name = missing && (missing[1] || missing[2]);
        if (name) {
            console.error('This program needs the host function `env.' + name +
                '`, which `astrixa run` does not provide.');
        } else {
            console.error('Runtime error: ' + (error && error.message));
        }
        process.exit(1);
    }
}

run();
"#;

    // Write an ephemeral JS runner file
    let temp_js = wasm_file.parent().unwrap().join("_run_ephemeral.js");
    std::fs::write(&temp_js, js_runner).map_err(|e| format!("Failed to create runner: {}", e))?;

    // Execute with Node.js, passing the program as an argument
    let output = Command::new("node").arg(&temp_js).arg(wasm_file).output();

    // Clean up runner file
    let _ = std::fs::remove_file(&temp_js);

    match output {
        Ok(output) => {
            // Print stdout
            if !output.stdout.is_empty() {
                print!("{}", String::from_utf8_lossy(&output.stdout));
            }

            // Print stderr
            if !output.stderr.is_empty() {
                eprint!("{}", String::from_utf8_lossy(&output.stderr));
            }

            if !output.status.success() {
                return Err("Program exited with error".to_string());
            }

            Ok(())
        }
        Err(e) => Err(format!("Failed to execute: {}. Is Node.js installed?", e)),
    }
}

/// Whether Node can resolve `wabt` from the directory the program will run in.
///
/// Resolution is relative to the runner, which sits in the build output next to
/// the program, so the project is what decides the answer - not wherever the
/// toolchain happens to be installed.
fn wabt_is_available(wasm_file: &Path) -> bool {
    let project_dir = match wasm_file.parent().and_then(|p| p.parent()) {
        Some(dir) => dir,
        None => return false,
    };

    Command::new("node")
        .arg("-e")
        // Exit status is what matters, so the resolved path is discarded.
        .arg("require.resolve('wabt')")
        .current_dir(project_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
