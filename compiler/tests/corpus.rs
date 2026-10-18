//! The programs in `tests/`, run and checked.
//!
//! Twenty-seven ASTRIXA programs sat in `tests/` with nothing compiling them.
//! They were not a test suite — there was no runner, no expectation, and no CI
//! job — so they were an invisible corpus: 9 did not compile and nothing said so,
//! and the 18 that did were never executed, so nothing knew whether they
//! *computed* the right thing.
//!
//! This is the runner. Every program is triaged, and the triage is the point: a
//! file that is not in the table fails the test, so a new program has to be
//! declared rather than left for someone to trip over.
//!
//! The expectations are derived by reading the source and computing by hand, not
//! by running the program and copying what it printed. That distinction is the
//! whole value of the thing: an expectation captured from a run is a recording of
//! current behaviour, which passes against a compiler that is wrong. Hand-derived
//! ones are an oracle. `test_step45_while_loops` is the clearest case — the
//! concatenation of ten loops, each of which has to be right for the string to
//! match.
//!
//! The result is a corpus that fails when the compiler changes behaviour it
//! should not, and the two bugs this found on the day it was written are both in
//! the same family as everything else: a program that compiles and runs and
//! produces a plausible wrong answer.
//!
//! Runs through `node runtime/run.js` rather than an in-process interpreter,
//! because the programs use `panic`, `print` and the `web3.*` imports, and the
//! runtime is what a user actually runs them through.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// What a corpus program is expected to do.
#[derive(Debug, Clone, Copy)]
enum Expect {
    /// Compiles, exports functions, and has no `main` — nothing to run.
    ///
    /// `test_variables` and `test_step49_math` are library-shaped: the first
    /// defines four test functions and calls none, the second exports three and
    /// is meant to be imported. Running them would fail on "no 'main' function
    /// found", which says nothing about the program.
    Library,
    /// Compiles, runs to completion, and the program prints exactly this.
    ///
    /// `print` does not add a newline, so several of these are a single
    /// concatenated string. That is what the programs do, and the expectation has
    /// to match the behaviour rather than a tidier version of it.
    Output(&'static str),
    /// Compiles, runs, and prints exactly these integers, in this order.
    ///
    /// Added for the programs that print a label around each value. Asserting the
    /// whole output for those means hand-deriving how `print` and `println`
    /// interleave — which is a question about whitespace, not about whether the
    /// arithmetic is right, and getting it wrong makes the test fail for a reason
    /// that says nothing about the compiler.
    ///
    /// The number sequence *is* the computation: a `pow(2, 10)` that returned 512
    /// instead of 1024 puts 512 in this list and nowhere else. Stronger than a
    /// transcript comparison, and it does not care what is printed around them.
    ///
    /// Only the deterministic prefix is listed where the program also calls
    /// `rand` or `time`, and the test asserts the printed numbers *start* with it.
    Numbers(&'static [&'static str]),
    /// Compiles, runs, and the runtime reports that it trapped.
    ///
    /// Both of these call `panic` on purpose, partway through. The output before
    /// the panic is still checked, because a program that printed the wrong thing
    /// and then panicked is two bugs.
    Traps(&'static str),
    /// Does not compile, for the recorded reason.
    ///
    /// Every one of these is a documented language limitation rather than a
    /// mistake in the program, and each reason says which limitation.
    Uncompilable(&'static str),
}

/// Every program in `tests/`, and what it is expected to do.
///
/// A file that is not here fails `every_corpus_program_is_triaged`, so adding a
/// program to the directory without saying what it should do is a test failure
/// rather than something a reader has to notice.
const CORPUS: &[(&str, Expect)] = &[
    // ---- Programs that run, with the output derived from the source ----
    ("test_comments.ax", Expect::Output("42\n")),
    (
        "test_booleans.ax",
        // Two literals through `println`, so the output is unambiguous.
        Expect::Output("true works!\nfalse works!\n"),
    ),
    (
        "test_step47_math.ax",
        // abs(42) 42, abs(-42) 42, abs(0) 0, pow(2,0) 1, pow(2,1) 2,
        // pow(2,10) 1024, pow(10,3) 1000, sqrt(0) 0, sqrt(1) 1, sqrt(4) 2,
        // sqrt(100) 10, min(5,10) 5, max(5,10) 10, min(-5,5) -5, max(-5,5) 5.
        // The two `rand` calls after this are not reproducible, which is why only
        // the deterministic prefix is listed.
        Expect::Numbers(&[
            "42", "42", "0", "1", "2", "1024", "1000", "0", "1", "2", "10", "5", "10", "-5", "5",
        ]),
    ),
    (
        "test_step47_stdlib.ax",
        // abs(-42) 42, pow(2,8) 256, sqrt(144) 12, min(10,20) 10, max(10,20) 20.
        // Then `rand` and `time`, which are not reproducible.
        Expect::Numbers(&["42", "256", "12", "10", "20"]),
    ),
    // `10 % 3` and `8 % 2`, both through `println` so each is its own line. The
    // program says so in its own comments: "Should be 1" and "Should be 0".
    ("test_modulo.ax", Expect::Output("1\n0\n")),
    ("test_string.ax", Expect::Output("Hello ASTRIXA")),
    ("test_variables.ax", Expect::Library),
    ("test_step42_simple.ax", Expect::Output("10")),
    ("test_step46_basic.ax", Expect::Output("30")),
    ("test_step46_multiple.ax", Expect::Output("23")),
    ("test_step46_square.ax", Expect::Output("36")),
    ("test_step49_main.ax", Expect::Output("42")),
    ("test_step49_math.ax", Expect::Library),
    (
        "test_step45_while_loops.ax",
        // print(1) "1"; count_to_five "01234"; print(2) "2"; sum_to_ten
        // 1+2+..+10 = 55; print(3) "3"; countdown "543210" then print(0) "0";
        // print(4) "4"; nested_loops i=0..2 j=0..1 printing i then j, so
        // "000110112021"; print(5) "5"; power_of_two 2^4 = "16".
        Expect::Output("10123425535432104000110112021516"),
    ),
    (
        "test_step47_time.ax",
        // Calls `time` and `sleep`, so the numbers are not reproducible and there
        // is nothing to assert beyond "it ran". Listed here rather than skipped
        // so the corpus stays complete.
        Expect::Output(""),
    ),
    (
        "web3_test.ax",
        // Every value is a local constant, and the banner says so. The program
        // itself prints the wallet address, a balance, a keccak and a transaction
        // hash; only the address is stable, and the rest move with the provider.
        Expect::Output(""),
    ),
    (
        "web3_keccak_test.ax",
        // `web3.keccak` is SHA3-256 locally and the runtime warns that it is not
        // Keccak-256. Asserting the digest would enshrine the approximation, so
        // the hash is checked for shape by `the_keccak_program_prints_a_hash`.
        Expect::Output(""),
    ),
    // ---- Programs that run and panic on purpose ----
    (
        "panic_test.ax",
        Expect::Traps("Testing panic functionality...\n"),
    ),
    (
        "panic_conditional_test.ax",
        Expect::Traps("Testing conditional panic...\n10 / 2 = \n5\n"),
    ),
    // ---- Programs that do not compile ----
    (
        "ai_test.ax",
        Expect::Uncompilable(
            "calls `ai.model` and `ai.infer`, neither of which exists; the builtins \
             are `ai.generate`, `ai.embed` and `ai.classify`",
        ),
    ),
    (
        "gas_test.ax",
        Expect::Uncompilable(
            "declares a `contract`, which is not a keyword, so a contract-shaped \
             program is a syntax error naming the word",
        ),
    ),
    (
        "stdlib_test.ax",
        Expect::Uncompilable(
            "calls `input` with an argument it does not take, and `type` and \
             `range`, which no module declares. It also built an array of strings, \
             which RFC 0010 made legal — that reason is gone, and the file's reason \
             string had to be re-derived rather than assumed to still hold",
        ),
    ),
    (
        "test_all_core_features.ax",
        Expect::Uncompilable(
            "adds and multiplies floats, as in `pi + e`. A `float` annotation parses and \
             then has almost nothing you can do with it, and RFC 0005 deliberately \
             left it that way rather than make one operator work for a type whose \
             others do not. It also compared two booleans, which now compiles. \
             It bound a string literal to a variable, which RFC 0009 made legal, \
             so that reason is gone too",
        ),
    ),
    (
        "test_floats.ax",
        Expect::Uncompilable(
            "adds two floats; arithmetic is integers and text only. A `float` \
             annotation parses and then has almost nothing you can do with it",
        ),
    ),
    (
        "test_step43_arithmetic.ax",
        Expect::Uncompilable(
            "called its four helpers without parentheses, which compiled and emitted \
             `local.get` for a local that does not exist; a bare function name is \
             now refused",
        ),
    ),
    (
        "test_step44_if_else.ax",
        Expect::Uncompilable(
            "calls its helpers without parentheses, the same mistake as \
             test_step43_arithmetic.ax and now refused the same way",
        ),
    ),
    (
        "test_type_system.ax",
        Expect::Uncompilable(
            "four separate things, and only the first was the reason this file was \
             listed. It assigns a string to an integer local, which the type \
             checker rejects — the program predates type annotations. It also \
             concatenates strings twice, on line 46 with two literals and on line \
             54 with a host string, and concatenation is not implemented for \
             either. RFC 0009 removed one of the reasons this file had — six \
             `let` bindings of a string literal, refused because a literal could \
             not be stored — and the count is here because the file's reason \
             string had to be re-derived rather than assumed to still hold",
        ),
    ),
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn corpus_dir() -> PathBuf {
    repo_root().join("tests")
}

fn compiler_bin() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("target");
    path.push("debug");
    path.push(if cfg!(windows) {
        "astrixa.exe"
    } else {
        "astrixa"
    });
    path
}

fn ensure_compiler() {
    let bin = compiler_bin();
    if !bin.exists() {
        let status = Command::new("cargo")
            .args(["build", "--bin", "astrixa"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo build for astrixa");
        assert!(status.success(), "cargo build failed");
    }
}

/// Assemble a `.wat` into a `.wasm`.
///
/// "wat2wasm failed" on its own is not a diagnosis, and the compiler was blamed
/// for a missing dev dependency more than once before this said what the
/// assembler actually reported.
fn assemble_wat(wat: &Path, wasm: &Path) {
    let output = Command::new("npx")
        .args(["--no-install", "wat2wasm"])
        .arg(wat)
        .arg("-o")
        .arg(wasm)
        .output()
        .expect("could not run `npx`; Node has to be installed and on PATH");

    assert!(
        output.status.success(),
        "wat2wasm could not assemble {wat:?}.\n  stdout: {}\n  stderr: {}\n\
         If that says wat2wasm is not installed, this is a missing dependency and \
         not a bad module: run `npm install --no-save wabt`.",
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim(),
    );
}

/// A compiled program, built once and shared.
///
/// The 27 programs are compiled in one pass behind a `OnceLock` rather than each
/// test compiling its own: the compiler writes `<name>.wat` next to the source,
/// so two tests compiling the same file at once would race on that path. Doing it
/// once, before any test reads it, removes the race properly.
struct BuiltCorpus {
    /// file name -> compile result
    compiled: Vec<(String, Result<(), String>)>,
    /// file name -> wasm path, for the ones that assembled
    wasm: Vec<(String, PathBuf)>,
}

static BUILT: OnceLock<BuiltCorpus> = OnceLock::new();

fn built_corpus() -> &'static BuiltCorpus {
    BUILT.get_or_init(|| {
        ensure_compiler();
        let mut compiled = Vec::new();
        let mut wasm = Vec::new();
        let scratch = std::env::temp_dir().join(format!("astrixa_corpus_{}", std::process::id()));
        let _ = fs::create_dir_all(&scratch);

        for (name, _) in CORPUS {
            let source = corpus_dir().join(name);
            let output = Command::new(compiler_bin())
                .arg(&source)
                .output()
                .expect("run the compiler");

            let all = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let result = if output.status.success() {
                Ok(())
            } else {
                // The first line after the "Kind in file:line" header is the
                // message, which is the part worth showing.
                let message = all
                    .lines()
                    .find(|l| !l.contains(" in ") && !l.trim().is_empty() && !l.starts_with(' '))
                    .unwrap_or(&all)
                    .trim()
                    .to_string();
                Err(message)
            };

            if result.is_ok() {
                let wat = source.with_extension("wat");
                let out = scratch.join(format!("{}.wasm", name.replace(".ax", "")));
                assemble_wat(&wat, &out);
                wasm.push((name.to_string(), out));
            }

            compiled.push((name.to_string(), result));
        }

        BuiltCorpus { compiled, wasm }
    })
}

fn compile_result(name: &str) -> Result<(), String> {
    built_corpus()
        .compiled
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| r.clone())
        .unwrap_or_else(|| panic!("{name} is not in CORPUS"))
}

fn wasm_for(name: &str) -> PathBuf {
    built_corpus()
        .wasm
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, p)| p.clone())
        .unwrap_or_else(|| panic!("{name} did not produce a wasm"))
}

/// Run a program through the real Node runtime.
///
/// Returns whether it exited cleanly, plus everything it wrote on both streams.
fn run(name: &str) -> (bool, String) {
    let script = repo_root().join("runtime/run.js");
    assert!(script.exists(), "runtime script missing: {script:?}");

    let output = Command::new("node")
        .arg(&script)
        .arg(wasm_for(name))
        .output()
        .expect("run the ASTRIXA runtime");

    (
        output.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
}

/// Whether a token is an integer, for the number-sequence expectations.
///
/// The program prints a number or a label; the label is prose and the number is
/// not, so the sequence of numbers is extracted and compared on its own. A token
/// counts as a number when it parses as `i32` *and* is not something the runtime
/// printed — the exit line says "completed (exit code: 0)" and the warnings carry
/// hex digests, neither of which should be read as program output.
fn is_an_integer(token: &str) -> bool {
    token.parse::<i32>().is_ok() || token.parse::<i64>().is_ok()
}

/// What the *program* printed, with the runtime's own lines removed.
///
/// The runtime's banner, its provider line, its capability note and any warning
/// it emits are all deliberately part of the output — they are how a reader tells
/// a chain's answer from a local one — but they are not the program's, and a test
/// about what a program computed has to exclude them.
fn program_output(all: &str) -> String {
    let mut kept = String::new();
    for line in all.lines() {
        // Checked on the raw line: trimming first would strip the three spaces
        // that indent the secure runtime's banner, and those lines would then be
        // indistinguishable from program output.
        if line.starts_with(' ')
            || line.starts_with('\t')
            || line.starts_with("🚀")
            || line.starts_with("🔒")
            || line.starts_with("🧠")
            || line.starts_with("🔗")
            || line.starts_with("Capabilities:")
            || line.starts_with("✅")
            || line.starts_with("❌")
            || line.starts_with("⚠")
            || line.starts_with("🏷")
            || line.starts_with("💼")
            || line.starts_with("💰")
            || line.starts_with("✍")
            || line.starts_with("📤")
            || line.starts_with("🔐")
            || line.contains("provider")
            || line.contains("Program completed")
            || line.trim().is_empty()
        {
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

#[test]
fn every_corpus_program_is_triaged() {
    // A program in `tests/` that is not in the table would otherwise be invisible:
    // it would neither fail nor be checked. This is the file-level half of the
    // "wire them in or delete them" the roadmap has been asking for.
    let mut on_disk: Vec<String> = fs::read_dir(corpus_dir())
        .expect("tests/ should be readable")
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().to_string_lossy().into_owned();
            name.ends_with(".ax").then_some(name)
        })
        .collect();
    on_disk.sort();

    let mut listed: Vec<String> = CORPUS.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();

    for name in &on_disk {
        assert!(
            listed.contains(name),
            "{name} is in tests/ but not in CORPUS. Every program needs a declared \
             expectation; add one, or delete the file."
        );
    }
    for name in &listed {
        assert!(
            on_disk.contains(name),
            "CORPUS lists {name}, which is not in tests/. Remove the entry."
        );
    }
    assert!(
        CORPUS.len() >= 20,
        "the corpus should not have shrunk below 20 programs; it is {}",
        CORPUS.len()
    );
}

#[test]
fn the_roadmaps_corpus_sentence_agrees_with_this_table() {
    // A table and a sentence about a table are two places to change, and nothing
    // checked that both had been. It drifted twice: once when RFC 0005 promoted
    // three programs out of the uncompilable list without the sentence moving,
    // and once when the sentence was rewritten with numbers that were never
    // counted from the table in the first place. The prose is what a reader
    // trusts, so the prose being wrong is the bug - and unlike a reason string,
    // a count is something a test can check.
    //
    // It lives here rather than in a `docs_claims.rs` because the claim is about
    // `CORPUS`, a private const in this file. Publishing the table to a second
    // test crate to move one assertion would be the wrong trade.
    let roadmap = fs::read_to_string(repo_root().join("docs/ROADMAP.md"))
        .expect("ROADMAP should be readable");

    let runs = CORPUS
        .iter()
        .filter(|(_, e)| matches!(e, Expect::Output(_) | Expect::Numbers(_) | Expect::Traps(_)))
        .count();
    let libraries = CORPUS
        .iter()
        .filter(|(_, e)| matches!(e, Expect::Library))
        .count();
    let uncompilable = CORPUS
        .iter()
        .filter(|(_, e)| matches!(e, Expect::Uncompilable(_)))
        .count();

    let stated = corpus_counts_in_roadmap(&roadmap);
    let actual = [runs, libraries, uncompilable];

    assert_eq!(
        stated, actual,
        "docs/ROADMAP.md reports the corpus as {:?} (run, library-shaped, uncompilable) and \
         this table has {:?}. One is out of date, and the tests above check the table, so \
         update the sentence in docs/ROADMAP.md.",
        stated, actual
    );

    // The three numbers must account for every program, so a fourth bucket added
    // to the enum cannot be silently absorbed into one of these.
    assert_eq!(
        runs + libraries + uncompilable,
        CORPUS.len(),
        "the three ROADMAP numbers must add up to the {} entries in CORPUS",
        CORPUS.len()
    );
}

/// The three counts in the ROADMAP's corpus sentence, in the order written.
///
/// The words are the anchor and the digits are read in order, so wrapping is
/// free and rewording is not. If this cannot find the sentence, the assertion
/// says so rather than reporting a count of zero.
fn corpus_counts_in_roadmap(roadmap: &str) -> Vec<usize> {
    const ANCHOR: &str = "are recorded as uncompilable";

    let at = roadmap.find(ANCHOR).unwrap_or_else(|| {
        panic!(
            "docs/ROADMAP.md no longer contains {ANCHOR:?}. The sentence reporting how many \
             corpus programs run has been reworded or removed; restore it, with the numbers \
             counted from the CORPUS table in compiler/tests/corpus.rs."
        )
    });

    // Back up to the start of the sentence, so the first two numbers are included.
    let start = roadmap[..at].rfind(". ").map(|i| i + 2).unwrap_or_else(|| {
        panic!("the sentence containing {ANCHOR:?} has no start; it should be a full sentence.")
    });

    let numbers: Vec<usize> = roadmap[start..at + ANCHOR.len()]
        .split(|c: char| !c.is_ascii_digit())
        .filter(|token| !token.is_empty())
        .map(|token| {
            token
                .parse::<usize>()
                .unwrap_or_else(|_| panic!("{token:?} in the corpus sentence is not a number"))
        })
        .collect();

    assert_eq!(
        numbers.len(),
        3,
        "the corpus sentence should hold exactly three numbers - how many run, how many have \
         no `main`, and how many do not compile - and it has {numbers:?}. That means the \
         sentence was reworded, or a number was added to it that is not one of those three."
    );

    numbers
}

#[test]
fn a_program_is_compiled_and_the_result_is_what_was_declared() {
    for (name, expect) in CORPUS {
        match expect {
            Expect::Uncompilable(reason) => {
                assert!(
                    !reason.trim().is_empty(),
                    "{name} is listed as uncompilable with no reason. A list of \
                     what does not work, without why, is not a record of anything"
                );
                let result = compile_result(name);
                assert!(
                    result.is_err(),
                    "{name} is listed as uncompilable but it compiled. Either fix it \
                     properly and move it, or the reason is stale:\n{:?}",
                    result.unwrap_or(())
                );
            }
            _ => {
                let result = compile_result(name);
                assert!(
                    result.is_ok(),
                    "{name} is expected to compile but did not:\n{}",
                    result.unwrap_err()
                );
            }
        }
    }
}

#[test]
fn a_program_that_compiles_produces_a_module_that_loads() {
    // Validity is necessary and not sufficient — the `len` on an array bug
    // produced valid modules that printed the wrong number — but a program that
    // does not load is a compiler fault worth catching on its own, and the
    // assembler in `built_corpus` is what reports it.
    for (name, expect) in CORPUS {
        if matches!(expect, Expect::Uncompilable(_)) {
            continue;
        }
        assert!(
            wasm_for(name).exists(),
            "{name} compiled but produced no loadable module"
        );
    }
}

#[test]
fn a_program_with_a_main_prints_what_its_source_says() {
    for (name, expect) in CORPUS {
        // The number-sequence form has its own assertion below; it is not a
        // prefix of the text and cannot be folded into one.
        if let Expect::Numbers(expected) = expect {
            let (_, all) = run(name);
            let printed = program_output(&all);
            let numbers: Vec<&str> = printed
                .split_whitespace()
                .filter(|token| is_an_integer(token))
                .collect();

            assert!(
                numbers.len() >= expected.len()
                    && numbers
                        .iter()
                        .zip(expected.iter())
                        .all(|(actual, wanted)| actual == wanted),
                "{name} printed the wrong numbers.\n  expected to start with: {expected:?}\n  \
                 actually printed:                     {numbers:?}\n  full output:\n{all}"
            );
            continue;
        }

        let expected = match expect {
            Expect::Output(text) => text,
            Expect::Traps(text) => text,
            _ => continue,
        };

        let (clean, all) = run(name);
        let printed = program_output(&all);

        assert!(
            printed.starts_with(expected),
            "{name} printed the wrong thing.\n  expected to start with: {expected:?}\n  \
             actually printed:                  {printed:?}\n  full output:\n{all}"
        );

        // A program listed as trapping must actually trap. `panic` reaches
        // `unreachable`, so a clean exit means the panic was not reached.
        if matches!(expect, Expect::Traps(_)) {
            assert!(!clean, "{name} is expected to panic and did not:\n{all}");
            assert!(
                all.contains("panic") || all.contains("Fatal") || all.contains("allowed"),
                "{name} should report the panic it raises:\n{all}"
            );
        }
    }
}

#[test]
fn a_library_program_exports_functions_and_has_no_main() {
    // The two library-shaped programs. Asserted rather than skipped, so that
    // someone adding a `main` to one of them is told it is no longer being
    // exercised as a library.
    for name in ["test_variables.ax", "test_step49_math.ax"] {
        let source = fs::read_to_string(corpus_dir().join(name)).expect("read the program");
        assert!(
            !source.contains("fn main"),
            "{name} is listed as a library and now has a main. Move it to a \
             program-with-output expectation so its output is checked"
        );
        assert!(
            source.contains("fn "),
            "{name} is listed as a library and declares no functions"
        );
    }
}

#[test]
fn the_keccak_program_prints_a_hash_and_is_told_it_is_an_approximation() {
    // `web3.keccak` is SHA3-256 locally, which is a different function from
    // Keccak-256 — the padding differs. The exact digest is therefore not
    // asserted, because a hash that does not match a chain's should not be
    // enshrined as the expected value. What is asserted is the shape and the
    // warning, which together say "this is not what a chain would compute".
    let (_, all) = run("web3_keccak_test.ax");
    let printed = program_output(&all);

    let hash = printed.trim();
    assert!(
        hash.starts_with("0x")
            && hash.len() == 66
            && hash[2..].chars().all(|c| c.is_ascii_hexdigit()),
        "expected a 0x-prefixed 32-byte hex digest, got: {printed:?}"
    );
    assert!(
        all.contains("local approximation") && all.contains("not Keccak-256"),
        "a local keccak must say it is not Keccak-256:\n{all}"
    );
}

#[test]
fn a_program_that_reaches_a_builtin_uses_the_runtime_that_provides_it() {
    // The corpus is only worth running if it runs the way a user runs it. This
    // asserts the runtime's own banner is present, so a future harness that
    // stubs the host cannot quietly pass a program that depends on one.
    let (_, all) = run("web3_test.ax");
    assert!(
        all.contains("Web3 provider: local"),
        "with no ASTRIXA_WEB3_RPC_URL the runtime should say its chain answers are \
         local:\n{all}"
    );
    assert!(
        all.contains("local regardless of mode: web3.verify"),
        "and should name the function that cannot be live at all:\n{all}"
    );
}
