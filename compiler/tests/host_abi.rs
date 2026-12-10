//! The host ABI, measured against the hosts that have to implement it.
//!
//! `codegen` decides the signature of every `env` import, and four separate
//! places have to agree with that decision: the Node runtime the docs point at,
//! the capability-gated runtime, the runner `astrixa run` writes beside the
//! program, and the playground. Nothing links them together.
//!
//! A module that imports a name a host does not provide still *validates* -
//! `wat_validity.rs` stays green - and a signature mismatch is not a validation
//! error either. The failure only appears when the module is instantiated, so
//! the mistake surfaces as a runtime error in front of a user, or as an
//! assertion in a test that registered its own copy of the import and never
//! noticed the real one had moved.
//!
//! RFC 0009 moved text from `(ptr, len)` pairs to one pointer to NUL-terminated
//! bytes, and every one of those arities changed with it. This file reads the
//! four hosts as text and compares them to the declarations in
//! `generate_import`, because that is the only check that fails while the diff
//! is still open.
//!
//! Reading the hosts as text is deliberate. A single shared table would have to
//! live in the compiler and be threaded into a browser bundle *and* into a
//! `const` inside a Rust raw string, and a test that consulted it could only
//! prove that the table agreed with itself - not that any host did. The hosts
//! are small, their `env` object is unambiguous, and a parse that stops finding
//! entries is a failure, not a silent pass.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// The host ABI an ordinary program can rely on wherever it is run.
///
/// These are the imports a `println` of either a string or a number needs, plus
/// the ones every program reaches through a host-produced string. The CLI
/// runner and the playground provide exactly this and nothing else: neither
/// loads files, talks to a chain, nor reads the clock, and a program that needs
/// more of the surface gets told which function it was missing rather than
/// receiving a stub that invents an answer.
///
/// `exit` joined this set with RFC 0011 §5.1. It was already in the language —
/// the registry has always called it `Core`, codegen has always emitted the
/// import — but the CLI runner and the playground did not provide it, so a
/// program that called `exit` died at instantiation with a `LinkError` on
/// those two hosts while running under `runtime/run.js`. Part 1 of §5.1 keeps
/// the capability difference this does *not* erase: the import exists
/// everywhere in `CORE`, but what a host *does* when it is called is the
/// host's own policy — `run_secure.js` still denies it by default, and a
/// browser cannot exit the way a Node process can.
const CORE: &[(&str, usize)] = &[
    ("print_text", 1),
    ("println_text", 1),
    ("print_int", 1),
    ("println_int", 1),
    ("len", 1),
    ("string_eq", 2),
    ("panic", 1),
    ("exit", 1),
    ("ai_generate", 1),
    ("ai_classify", 1),
    ("ai_embed", 1),
];

/// `runtime/run.js` also registers these. They predate the split between the
/// integer and text forms of `print`, and nothing in codegen emits them any
/// more - they are kept because a script loaded by hand may still call them.
const NODE_RUNTIME_LEGACY: &[(&str, usize)] = &[("print", 1), ("println", 1)];

/// The filesystem builtins. `runtime/run_secure.js` is the runtime that offers
/// them: capability-gated, with the read/write/delete calls behind a policy.
/// `runtime/run.js` has no `fs` surface at all, which is a deliberate choice
/// about what an ungated runtime will do with a program it was handed.
const FILESYSTEM: &[&str] = &["fs_read", "fs_write", "fs_delete"];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

/// Every `env` import `generate_import` can emit, with its parameter count.
///
/// Read out of the source rather than called: the function is private to the
/// compiler crate, and a caller would have to know the names in advance - which
/// is exactly the knowledge this file exists to supply.
///
/// The names come from the WAT the arm writes, not from the arm's own key. The
/// key is the registry name - `ai.classify`, `fs.write` - and codegen translates
/// it; comparing hosts against the keys would ask them to provide imports the
/// compiler never emits.
fn codegen_imports() -> BTreeMap<String, usize> {
    let path = repo_root().join("compiler/src/codegen/wasm.rs");
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} should be readable: {e}", path.display()));

    let start = source
        .find("fn generate_import(")
        .expect("codegen should declare generate_import");
    let end = source[start..]
        .find("fn generate_function")
        .map(|offset| start + offset)
        .expect("generate_import should be followed by generate_function");
    let body = &source[start..end];

    // `(import "env" "name"` as it is written inside a Rust string literal.
    let marker = r#"(import \"env\" \""#;

    let mut imports = BTreeMap::new();
    for line in body.lines() {
        let Some(at) = line.find(marker) else {
            continue;
        };
        let quoted = &line[at + marker.len()..];
        let name: String = quoted
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        // The `_ =>` arm builds its import from a `format!` placeholder, so the
        // name it would contribute is `{}`. It is not a declaration of anything.
        if name.is_empty() {
            continue;
        }
        assert!(
            imports.insert(name.clone(), param_count(line)).is_none(),
            "`{name}` is declared twice with different signatures"
        );
    }

    assert!(
        !imports.is_empty(),
        "no import declarations were found in {}",
        path.display()
    );

    imports
}

/// How many `(param …)` entries an arm's `(import …)` line declares.
fn param_count(line: &str) -> usize {
    match line.find("(param") {
        // `input`, `time` and `web3_wallet` take no parameters at all.
        None => 0,
        Some(at) => {
            let rest = &line[at + "(param".len()..];
            let end = rest
                .find(')')
                .expect("(param must be closed on the same line");
            rest[..end].split_whitespace().count()
        }
    }
}

/// Every `env` entry a host registers, with its parameter count.
fn host_imports(relative: &str) -> BTreeMap<String, usize> {
    let path = repo_root().join(relative);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} should be readable: {e}", path.display()));

    let block = env_block(&source, relative);
    let mut imports = BTreeMap::new();
    for line in block.lines() {
        if let Some((name, arity)) = entry(line) {
            imports.insert(name, arity);
        }
    }

    assert!(
        !imports.is_empty(),
        "no host imports were parsed out of {relative}; the `env` object either moved or \
         stopped looking like `name: (a, b) => …`"
    );

    imports
}

/// The body of the first `env: { … }` object, braces balanced.
fn env_block<'a>(source: &'a str, relative: &str) -> &'a str {
    let at = source
        .find("env: {")
        .unwrap_or_else(|| panic!("{relative} declares no `env` object to compare"));
    let open = at + "env: ".len();

    let mut depth = 0usize;
    let mut close = None;
    for (offset, character) in source[open..].char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }

    let close = close.unwrap_or_else(|| panic!("{relative}'s `env` object is never closed"));
    &source[open..=close]
}

/// One `name: (params) => …` line from an `env` object.
///
/// Everything else in the block - comments, the bodies of the functions, and
/// any nested object - is skipped by asking for an identifier followed by a
/// parenthesised parameter list and an arrow.
fn entry(line: &str) -> Option<(String, usize)> {
    let (name, value) = line.trim_start().split_once(':')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }

    let value = value.trim();
    let open = value.find('(')?;
    let close = value[open..].find(')')?;
    if !value[open + close + 1..].trim_start().starts_with("=>") {
        return None;
    }

    let params = value[open + 1..open + close].trim();
    let arity = if params.is_empty() {
        0
    } else {
        params.split(',').count()
    };

    Some((name.to_string(), arity))
}

/// The `CORE` table as a map, for comparing against a host's whole object.
fn core() -> BTreeMap<String, usize> {
    CORE.iter()
        .map(|(name, arity)| (name.to_string(), *arity))
        .collect()
}

fn assert_same_imports(
    host: &str,
    provided: &BTreeMap<String, usize>,
    expected: &BTreeMap<String, usize>,
    codegen: &BTreeMap<String, usize>,
) {
    assert_eq!(
        provided, expected,
        "{host} declares a different set of host imports from the one codegen emits. \
         Update the runner and this expectation together, or the programs that use the \
         changed builtin will fail to instantiate."
    );

    for (name, arity) in expected {
        match codegen.get(name) {
            Some(declared) => assert_eq!(
                declared, arity,
                "{host} provides `{name}` with {arity} parameter(s), which codegen does not declare \
                 that way - one of the two is not the ABI the compiler emits"
            ),
            // A host may register more than codegen emits, but only what is
            // written down here: anything else is an import nothing can ask
            // for, which is how the old two-pointer names survived the change.
            None => assert!(
                NODE_RUNTIME_LEGACY.iter().any(|(legacy, _)| legacy == name),
                "{host} registers `{name}`, which codegen never emits. Either codegen lost it or \
                 the host kept it: declare it in NODE_RUNTIME_LEGACY or remove it."
            ),
        }
    }
}

#[test]
fn the_secure_runtime_provides_exactly_what_codegen_can_emit() {
    let codegen = codegen_imports();
    let provided = host_imports("runtime/run_secure.js");

    assert_same_imports("runtime/run_secure.js", &provided, &codegen, &codegen);
}

#[test]
fn the_node_runtime_matches_codegen_minus_the_filesystem_builtins() {
    let mut expected = codegen_imports();
    for name in FILESYSTEM {
        expected.remove(*name);
    }
    for (name, arity) in NODE_RUNTIME_LEGACY {
        expected.insert(name.to_string(), *arity);
    }

    let provided = host_imports("runtime/run.js");
    assert_same_imports("runtime/run.js", &provided, &expected, &codegen_imports());
}

#[test]
fn the_cli_runner_provides_the_core_host_abi() {
    // The failure this pins down: the runner kept publishing `print_str` and
    // `println_str` - the two-pointer forms - after codegen moved to
    // `print_text`/`println_text`, so `astrixa run` of any program that printed
    // a string died at instantiation with an unresolved import, while every
    // test that registered its own imports stayed green.
    let provided = host_imports("astrixa-cli/src/commands/run.rs");
    assert_same_imports(
        "astrixa-cli/src/commands/run.rs",
        &provided,
        &core(),
        &codegen_imports(),
    );
}

#[test]
fn the_playground_provides_the_core_host_abi() {
    let provided = host_imports("playground/index.html");
    assert_same_imports(
        "playground/index.html",
        &provided,
        &core(),
        &codegen_imports(),
    );
}

// ------------------------------------------- the CORE set, instantiated

// The four tests above compare hosts as text. The two below go one stage
// further and instantiate a real module against a real import object built
// from each CORE host's parsed set, because the failure RFC 0011 §5.1 closed
// was an *instantiation* failure — a `LinkError` a text comparison can
// describe but only an instantiation can prove gone. `exit` is the import the
// exercise targets: it is the one name codegen can emit that the CLI runner
// and the playground used to lack, and the program below is the shape that
// used to die on them.

/// What the wasmi-side host keeps for these tests: the output the program
/// produced, and the code it asked to leave with, if it asked.
struct AbiHost {
    output: String,
    exit_code: Option<i32>,
}

/// Read a NUL-terminated string out of the module's exported memory, the way
/// every text builtin receives one.
fn read_c_string(caller: &wasmi::Caller<'_, AbiHost>, ptr: i32) -> String {
    let memory = match caller.get_export("memory") {
        Some(wasmi::Extern::Memory(memory)) => memory,
        _ => panic!("module did not export its memory"),
    };
    let bytes = memory.data(caller);
    let start = (ptr as usize).min(bytes.len());
    let end = bytes[start..]
        .iter()
        .position(|b| *b == 0)
        .map(|offset| start + offset)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

/// Register one host import with the signature codegen declares for it.
///
/// Every name a `CORE` host registers is covered here; an unknown name fails
/// the test rather than registering a stub, so the text tests above stay the
/// place that decides which names a host may provide.
macro_rules! abi_import {
    ($linker:expr, $name:literal, $f:expr $(,)?) => {{
        $linker
            .func_wrap("env", $name, $f)
            .unwrap_or_else(|e| panic!("host import {name} was rejected: {e}", name = $name));
    }};
}

fn register_host_imports(linker: &mut wasmi::Linker<AbiHost>, provided: &BTreeMap<String, usize>) {
    for (name, arity) in provided {
        match name.as_str() {
            "print_text" => abi_import!(
                linker,
                "print_text",
                |mut caller: wasmi::Caller<'_, AbiHost>, ptr: i32| {
                    let text = read_c_string(&caller, ptr);
                    caller.data_mut().output.push_str(&text);
                }
            ),
            "println_text" => abi_import!(
                linker,
                "println_text",
                |mut caller: wasmi::Caller<'_, AbiHost>, ptr: i32| {
                    let text = read_c_string(&caller, ptr);
                    caller.data_mut().output.push_str(&text);
                    caller.data_mut().output.push('\n');
                }
            ),
            "print_int" => abi_import!(
                linker,
                "print_int",
                |mut caller: wasmi::Caller<'_, AbiHost>, value: i32| {
                    caller.data_mut().output.push_str(&value.to_string());
                }
            ),
            "println_int" => abi_import!(
                linker,
                "println_int",
                |mut caller: wasmi::Caller<'_, AbiHost>, value: i32| {
                    caller.data_mut().output.push_str(&value.to_string());
                    caller.data_mut().output.push('\n');
                }
            ),
            // The legacy numeric shims `run.js` keeps for scripts loaded by
            // hand. Nothing codegen emits calls them any more.
            "print" => abi_import!(
                linker,
                "print",
                |mut caller: wasmi::Caller<'_, AbiHost>, value: i32| {
                    caller.data_mut().output.push_str(&value.to_string());
                }
            ),
            "println" => abi_import!(
                linker,
                "println",
                |mut caller: wasmi::Caller<'_, AbiHost>, value: i32| {
                    caller.data_mut().output.push_str(&value.to_string());
                    caller.data_mut().output.push('\n');
                }
            ),
            "len" => abi_import!(linker, "len", |caller: wasmi::Caller<'_, AbiHost>,
                                                 ptr: i32|
             -> i32 {
                read_c_string(&caller, ptr).len() as i32
            }),
            "string_eq" => {
                abi_import!(linker, "string_eq", |caller: wasmi::Caller<'_, AbiHost>,
                                                  a: i32,
                                                  b: i32|
                 -> i32 {
                    i32::from(read_c_string(&caller, a) == read_c_string(&caller, b))
                })
            }
            "panic" => abi_import!(
                linker,
                "panic",
                |_caller: wasmi::Caller<'_, AbiHost>, _ptr: i32| {
                    // None of the programs here panic; the import must merely exist
                    // with the signature codegen declares.
                }
            ),
            "exit" => abi_import!(linker, "exit", |mut caller: wasmi::Caller<'_, AbiHost>,
                                                   code: i32|
             -> Result<(), wasmi::Error> {
                // The Node hosts never return from `exit`: `process.exit` ends
                // the process, so nothing the module placed after the call
                // runs. Returning `Ok` here would let it run, which is not
                // what those hosts do. A trap is the wasmi-side equivalent of
                // the process ending — the only way a host function can stop
                // the module — so the code records the code and traps.
                caller.data_mut().exit_code = Some(code);
                Err(wasmi::Error::new("host process exited"))
            }),
            // Every remaining name exists so a host's parsed set is complete
            // and instantiation proves the set covers the module's imports.
            // None of the programs here calls them, so a return of `0` — the
            // pointer to the first byte of memory, or the integer zero — is
            // never observed.
            "ai_generate" | "ai_embed" | "ai_classify" | "hash" | "keccak" | "sha256" | "sqrt"
            | "web3_sign" | "web3_keccak" | "web3_send" | "fs_read" | "fs_delete" => {
                let name = name.clone();
                let f = move |_: wasmi::Caller<'_, AbiHost>, _: i32| -> i32 { 0 };
                match name.as_str() {
                    "ai_generate" => abi_import!(linker, "ai_generate", f),
                    "ai_embed" => abi_import!(linker, "ai_embed", f),
                    "ai_classify" => abi_import!(linker, "ai_classify", f),
                    "hash" => abi_import!(linker, "hash", f),
                    "keccak" => abi_import!(linker, "keccak", f),
                    "sha256" => abi_import!(linker, "sha256", f),
                    "sqrt" => abi_import!(linker, "sqrt", f),
                    "web3_sign" => abi_import!(linker, "web3_sign", f),
                    "web3_keccak" => abi_import!(linker, "web3_keccak", f),
                    "web3_send" => abi_import!(linker, "web3_send", f),
                    "fs_read" => abi_import!(linker, "fs_read", f),
                    "fs_delete" => abi_import!(linker, "fs_delete", f),
                    _ => unreachable!(),
                }
            }
            "fs_write" => abi_import!(linker, "fs_write", |_caller: wasmi::Caller<'_, AbiHost>,
                                                           _a: i32,
                                                           _b: i32|
             -> i32 { 0 }),
            "abs" => abi_import!(linker, "abs", |value: i32| -> i32 { value.abs() }),
            "rand" | "input" | "time" | "web3_wallet" | "web3_balance" => {
                let name = name.clone();
                let f = move |_: wasmi::Caller<'_, AbiHost>| -> i32 { 0 };
                match name.as_str() {
                    "sqrt" => abi_import!(linker, "sqrt", f),
                    "rand" => abi_import!(linker, "rand", f),
                    "input" => abi_import!(linker, "input", f),
                    "time" => abi_import!(linker, "time", f),
                    "web3_wallet" => abi_import!(linker, "web3_wallet", f),
                    "web3_balance" => abi_import!(linker, "web3_balance", f),
                    _ => unreachable!(),
                }
            }
            "pow" | "min" | "max" | "web3_verify" => {
                let name = name.clone();
                let f = move |_: wasmi::Caller<'_, AbiHost>, _: i32, _: i32| -> i32 { 0 };
                match name.as_str() {
                    "pow" => abi_import!(linker, "pow", f),
                    "min" => abi_import!(linker, "min", f),
                    "max" => abi_import!(linker, "max", f),
                    "web3_verify" => abi_import!(linker, "web3_verify", f),
                    _ => unreachable!(),
                }
            }
            "sleep" => abi_import!(
                linker,
                "sleep",
                |_caller: wasmi::Caller<'_, AbiHost>, _ms: i32| {}
            ),
            other => panic!(
                "`{other}` is registered by a host but has no signature here — \
                 either the host grew an import codegen does not emit (the text test \
                 says which) or this match is missing one"
            ),
        }
        // The text tests compare arities; wasmi has just checked the real ones.
        let _ = arity;
    }
}

/// Compile `source`, instantiate it against exactly `host`'s import set, run
/// `main`, and hand back what the run left behind.
fn run_under(host: &str, source: &str) -> (String, Option<i32>) {
    let provided = host_imports(host);

    let wat = astrixa::pipeline::compile_to_wat(source, Some("host_abi.ax"))
        .unwrap_or_else(|e| panic!("{host}: compilation failed: {e}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat)
        .unwrap_or_else(|e| panic!("{host}: generated WAT failed to encode: {e}"));

    let engine = wasmi::Engine::default();
    let module = wasmi::Module::new(&engine, &wasm[..]).expect("module should compile");
    let mut store = wasmi::Store::new(
        &engine,
        AbiHost {
            output: String::new(),
            exit_code: None,
        },
    );
    let mut linker = <wasmi::Linker<AbiHost>>::new(&engine);
    register_host_imports(&mut linker, &provided);

    // This is the line RFC 0011 §5.1's gap lived on: with `exit` missing from
    // the host's set, instantiation here fails the way the CLI runner and the
    // playground used to fail — an unresolved import, which neither surfaces
    // to a user as anything they can act on.
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .unwrap_or_else(|e| panic!("{host}: the module failed to instantiate: {e}"));

    // `main` returns the fabricated `0` every procedure ends with; the exit
    // above traps before it is reached.
    let main = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("module should export main");
    let _ = main.call(&mut store, ());

    let state = store.into_data();
    (state.output, state.exit_code)
}

/// A program that prints, calls `exit`, and would print again if the host let
/// the module continue past the call. The third line is the whole point: under
/// every Node host `process.exit` ends the process before it can run.
const EXIT_PROGRAM: &str = "fn main {\n  println(\"before\")\n  exit(3)\n  println(\"after\")\n}\n";

#[test]
fn a_program_calling_exit_runs_under_the_cli_runners_import_set() {
    let (output, exit_code) = run_under("astrixa-cli/src/commands/run.rs", EXIT_PROGRAM);
    assert_eq!(
        exit_code,
        Some(3),
        "the runner's exit must receive the code the program asked for"
    );
    assert_eq!(
        output, "before\n",
        "output before the exit arrives; nothing after it runs"
    );
}

#[test]
fn a_program_calling_exit_runs_under_the_playgrounds_import_set() {
    let (output, exit_code) = run_under("playground/index.html", EXIT_PROGRAM);
    assert_eq!(exit_code, Some(3));
    assert_eq!(output, "before\n");
}

#[test]
fn a_program_calling_exit_runs_under_both_node_runtimes_import_sets() {
    // The two hosts that always provided `exit` are held to the same
    // behavioural line as the two that just gained it: every supported host
    // that is *meant* to permit `exit` loads a program that uses it, and the
    // code reaches the host. `run_secure.js` denies the call by default — that
    // is its capability policy, not a missing import — and is covered on its
    // own terms by `scripts/test_exit_capability.sh`, against the real
    // runtime; this test only needs its import *set* to be sufficient.
    for host in ["runtime/run.js", "runtime/run_secure.js"] {
        let (output, exit_code) = run_under(host, EXIT_PROGRAM);
        assert_eq!(exit_code, Some(3), "{host} must pass the exit code through");
        assert_eq!(output, "before\n", "{host}: nothing after the exit runs");
    }
}

#[test]
fn a_program_without_exit_runs_under_every_hosts_import_set() {
    // The counterpart every rejection-style change needs: the hosts gained an
    // import, and a program that never mentions it is unaffected — same
    // output under all four sets.
    let source = "fn main {\n  println(\"plain\")\n}\n";
    for host in [
        "astrixa-cli/src/commands/run.rs",
        "playground/index.html",
        "runtime/run.js",
        "runtime/run_secure.js",
    ] {
        let (output, exit_code) = run_under(host, source);
        assert_eq!(output, "plain\n", "{host}");
        assert_eq!(exit_code, None, "{host}: exit was never called");
    }
}
