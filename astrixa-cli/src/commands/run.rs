// STEP 50: Run Command

use super::build;
use crate::config::{find_project_root, Config};
use colored::*;
use std::fs;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static RUNNER_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn run_project(release: bool) -> Result<(), String> {
    let root = find_project_root()?;
    let config = Config::load(root.join("astrixa.toml"))?;

    println!("{} {}", "Running".green().bold(), config.package.name);
    println!();

    // Build the project first
    build::build_project(release, None)?;

    let wat_file = root
        .join("build")
        .join(format!("{}.wat", config.package.name));
    if !wat_file.exists() {
        return Err("Build artifact not found. Build may have failed.".to_string());
    }

    let wasm_file = root
        .join("build")
        .join(format!("{}.wasm", config.package.name));
    let wat = fs::read_to_string(&wat_file)
        .map_err(|e| format!("Failed to read build artifact: {}", e))?;
    let bytes = astrixa::pipeline::assemble_wasm_bytes(&wat, astrixa::abi::CompileOptions::v0())
        .map_err(|e| format!("Failed to assemble ABI v0 WASM: {}", e))?;
    fs::write(&wasm_file, bytes).map_err(|e| format!("Failed to write WASM artifact: {}", e))?;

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
    check_node_version()?;

    // The runner is a fixed script: nothing about it varies with the program, so
    // the WASM path is passed as an argument instead of interpolated. That keeps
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

async function run() {
    const wasmPath = process.argv[2];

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
    // Where the next host-written string goes. The module exports its own bump
    // allocator as `__alloc`, and that export is the single authority over the
    // heap: the host used to keep a second cursor starting at the end of
    // linear memory while the module's allocator started after the static data
    // and grew upward through the same memory, so after enough array or record
    // allocations the module heap walked into the host's region and overwrote
    // live host strings - which then printed as empty text. Asking the module
    // for the block removes the second cursor entirely. The cursor below
    // survives only as a fallback for modules compiled before the export
    // existed; it cannot be made safe against a module that allocates, but a
    // pre-export module that never allocates still runs.
    let hostCursor = 0;
    let moduleAlloc = null;

    // Hand a string back the way the AI and Web3 builtins do: one pointer to a
    // NUL-terminated buffer, and nothing else.
    function allocHostString(text) {
        const bytes = Buffer.from(text, 'utf-8');
        const needed = bytes.length + 1;
        let ptr;
        if (moduleAlloc) {
            // Call first, take the view after: `__alloc` may grow memory, and
            // growth detaches every view of the old buffer.
            ptr = moduleAlloc(needed);
            if (ptr + needed > memory.buffer.byteLength) {
                throw new Error('__alloc returned an out-of-bounds pointer: ' + ptr);
            }
        } else {
            if (hostCursor === 0) {
                hostCursor = requireMemory().length;
            }
            if (hostCursor + needed > memory.buffer.byteLength) {
                const shortfall = hostCursor + needed - memory.buffer.byteLength;
                memory.grow(Math.ceil(shortfall / 65536));
            }
            ptr = hostCursor;
            hostCursor += needed;
        }
        const view = new Uint8Array(memory.buffer, ptr, needed);
        view.set(bytes);
        view[bytes.length] = 0;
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
            // Every text builtin below takes one pointer to NUL-terminated
            // bytes, which is what the compiler emits since RFC 0009. The
            // `(ptr, len)` pair these replaced is gone from codegen, so a host
            // that still declared it had no matching import to satisfy.
            print_text: (ptr) => process.stdout.write(readCString(ptr)),
            println_text: (ptr) => console.log(readCString(ptr)),
            print_int: (value) => process.stdout.write(String(value)),
            println_int: (value) => console.log(String(value)),

            // Bytes to the terminator, not the length of the decoded string:
            // a UTF-8 string reaches the module as bytes, and
            // `readCString(ptr).length` counts UTF-16 code units, so "é" came
            // out as 1 instead of 2. `runtime/run.js` scans for the same
            // reason, and the two have to agree.
            len: (ptr) => {
                const bytes = requireMemory();
                if (ptr < 0 || ptr >= bytes.length) {
                    return 0;
                }
                let end = ptr;
                while (end < bytes.length && bytes[end] !== 0) {
                    end += 1;
                }
                return end - ptr;
            },
            string_eq: (aPtr, bPtr) =>
                readCString(aPtr) === readCString(bPtr) ? 1 : 0,
            panic: (ptr) => {
                throw new Error('Panic: ' + readCString(ptr));
            },

            // RFC 0011 §5.1 added `exit` to the portable CORE surface. The
            // same behaviour as `runtime/run.js`: the code the program asked
            // for becomes the process's exit code, and the process ends, so
            // nothing the module placed after the call runs. Before this
            // import existed a program that called `exit` died at
            // instantiation with a LinkError naming an import the compiler
            // accepts and this runner did not provide.
            exit: (code) => {
                console.log(`\n🔚 Program exited with code: ${code}`);
                process.exit(code);
            },

            // The AI builtins. These are the local, deterministic answers, and
            // they are what a program built with this runner can see: there is no
            // provider here, so `ai.classify` cannot consult a model. They
            // match the runtimes in `runtime/run.js` so the same program behaves
            // the same way under either. `node runtime/run.js` is the one to use
            // when the answer should come from a real provider.
            //
            // One pointer each, as every other text builtin takes.
            ai_generate: (ptr) => allocHostString(
                '[AI Generated] Response to: ' + readCString(ptr)),
            ai_classify: (ptr) => {
                const text = readCString(ptr);
                console.log('[AI Classify] ' + text + ' -> positive');
                return allocHostString('positive');
            },
            ai_embed: (ptr) => {
                console.log('[AI Embed] ' + readCString(ptr));
                return allocHostString('[0.1, 0.2, 0.3, ...]');
            },
        },
    };

    try {
        const wasmBuffer = fs.readFileSync(wasmPath);
        const instantiated = await WebAssembly.instantiate(wasmBuffer, imports);
        memory = instantiated.instance.exports.memory;

        // The module's own allocator, if it exports one (every module compiled
        // since the shared-heap fix does). Host strings are allocated through
        // it, so they land in the same bump sequence as arrays and records
        // rather than in a second region the module heap can grow into.
        moduleAlloc =
            typeof instantiated.instance.exports.__alloc === 'function'
                ? instantiated.instance.exports.__alloc
                : null;

        const main = instantiated.instance.exports.main;
        if (typeof main !== 'function') {
            console.error('No main function found in ' + wasmPath);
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

    let runner_dir = wasm_file
        .parent()
        .ok_or_else(|| "WASM artifact has no parent directory.".to_string())?;
    let mut temp_runner = TemporaryRunner::create(runner_dir, js_runner)?;

    let output = Command::new("node")
        .arg(temp_runner.path())
        .arg(wasm_file)
        .output();

    temp_runner
        .cleanup()
        .map_err(|e| format!("Failed to remove temporary runner: {}", e))?;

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
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(
            "Node.js is required for `astrixa run`, but `node` was not found on PATH. \
             Install Node.js from https://nodejs.org/ and try again."
                .to_string(),
        ),
        Err(e) => Err(format!("Failed to start Node.js: {}", e)),
    }
}

fn check_node_version() -> Result<(), String> {
    let output = Command::new("node")
        .arg("--version")
        .output()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "Node.js 16 or newer is required for `astrixa run`, but `node` was not found on PATH. \
                 Install Node.js from https://nodejs.org/ and try again."
                    .to_string()
            } else {
                format!("Could not check the Node.js version: {}", e)
            }
        })?;

    if !output.status.success() {
        return Err(format!(
            "Could not check the Node.js version: {}. Install Node.js 16 or newer from https://nodejs.org/.",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    let version = String::from_utf8_lossy(&output.stdout);
    let version = version.trim();
    let major = version
        .strip_prefix('v')
        .unwrap_or(version)
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .ok_or_else(|| {
            format!("Could not parse Node.js version '{version}'. Install Node.js 16 or newer from https://nodejs.org/.")
        })?;

    if major < 16 {
        return Err(format!(
            "Node.js 16 or newer is required for `astrixa run`; found {version}. \
             Update Node.js from https://nodejs.org/."
        ));
    }

    Ok(())
}

struct TemporaryRunner {
    path: Option<PathBuf>,
}

impl TemporaryRunner {
    fn create(directory: &Path, contents: &str) -> Result<Self, String> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("Could not create temporary runner name: {}", e))?
            .as_nanos();

        for _ in 0..32 {
            let sequence = RUNNER_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(
                ".astrixa-runner-{}-{timestamp}-{sequence}.js",
                std::process::id()
            ));

            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let runner = Self { path: Some(path) };
                    let write_result = file.write_all(contents.as_bytes());
                    drop(file);
                    write_result.map_err(|e| format!("Failed to write temporary runner: {}", e))?;
                    return Ok(runner);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("Failed to create temporary runner: {}", error));
                }
            }
        }

        Err("Could not allocate a unique temporary runner file.".to_string())
    }

    fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("runner path exists until cleanup")
    }

    fn cleanup(&mut self) -> io::Result<()> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };

        match fs::remove_file(path) {
            Ok(()) => {
                self.path = None;
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.path = None;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

impl Drop for TemporaryRunner {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}
