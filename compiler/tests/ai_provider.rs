//! Tests for the live AI provider path.
//!
//! The `ai.*` builtins used to return constants from the runtime process. These
//! tests pin down the behaviour that replaced it, using a stub HTTP server on
//! localhost rather than a real API, so they need no key and no outbound
//! network.
//!
//! The property under test throughout is that an answer reaches the program from
//! where the runtime says it did. A test that ran the provider once and compared
//! a transcript would pass just as well against the old constants, so each one
//! varies the provider's answer and requires the program's decision to follow.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Distinguishes concurrently started stubs within this test process.
static STUB_SEQUENCE: AtomicU32 = AtomicU32::new(0);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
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

/// A stub provider listening on a free port, killed when it goes out of scope.
struct StubProvider {
    child: Child,
    port: u16,
    ready_file: PathBuf,
}

impl StubProvider {
    /// Start a stub that answers `classify` requests with `classification`.
    fn start(classification: &str) -> StubProvider {
        StubProvider::start_with_args(&["--classify", classification])
    }

    fn start_with_args(extra: &[&str]) -> StubProvider {
        // The ready file has to be unique per stub, not per configuration.
        //
        // Tests in this file run in parallel threads and several of them start a
        // stub with the same arguments, so a name derived from the arguments
        // alone was shared. Each `start` then deleted the file the others wrote,
        // and a test could find a neighbour's file, decide its own provider was
        // listening, and run the program against a port nothing had bound yet -
        // which surfaced as an unexplained "runtime failed" with no output.
        let sequence = STUB_SEQUENCE.fetch_add(1, Ordering::SeqCst);
        let unique = format!(
            "astrixa_stub_{}_{sequence}_{}",
            std::process::id(),
            extra.join("_").replace([' ', '/', ':'], "_")
        );
        let ready_file = std::env::temp_dir().join(format!("{unique}.ready"));

        // Remove any file left by an earlier run, so its presence can only mean
        // this process is listening.
        let _ = fs::remove_file(&ready_file);

        let script = repo_root().join("runtime/test_support/stub_openai.js");
        assert!(script.exists(), "stub provider script missing: {script:?}");

        // Port 0 lets the OS pick a free port at bind time. Guessing one - bind
        // an ephemeral port, read it, release it, then hand it to the stub -
        // leaves a window in which something else takes it, and the stub then
        // never reports itself listening. That failed about one run in four.
        let port_arg = "0".to_string();
        let ready_arg = ready_file.to_string_lossy().to_string();

        let child = Command::new("node")
            .arg(&script)
            .arg("--port")
            .arg(&port_arg)
            .arg("--ready-file")
            .arg(&ready_arg)
            .args(extra)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn the stub provider");

        let mut stub = StubProvider {
            child,
            port: 0,
            ready_file,
        };
        stub.port = stub.wait_until_listening();
        stub
    }

    /// Wait for the stub to bind, and return the port it actually got.
    ///
    /// The stub writes the ready file from inside its listen callback, so seeing
    /// the file means the port is bound and a request cannot be refused. The
    /// file holds the port rather than the test assuming it, because the stub
    /// was told port 0 and the OS chose.
    fn wait_until_listening(&self) -> u16 {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if let Ok(contents) = fs::read_to_string(&self.ready_file) {
                if let Ok(port) = contents.trim().parse::<u16>() {
                    return port;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("the stub provider never reported that it was listening");
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }
}

impl Drop for StubProvider {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.ready_file);
    }
}

fn ensure_compiler() -> PathBuf {
    let bin = compiler_bin();
    if !bin.exists() {
        let status = Command::new("cargo")
            .args(["build", "--bin", "astrixa"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo build for astrixa");
        assert!(status.success(), "cargo build failed");
    }
    bin
}

/// The compiled flagship module, built once for the whole test binary.
///
/// Eleven tests want it, and they run in parallel. A shared fixed filename was
/// the problem: one test could read the file while another was part-way through
/// writing it, and the runtime reported a truncated module as "BufferSource
/// argument is empty". Building once behind a `OnceLock` removes the race
/// properly - the file is complete before any caller can be handed its path -
/// and stops the same module being compiled eleven times.
static FLAGSHIP_WASM: OnceLock<PathBuf> = OnceLock::new();

/// Assemble a `.wat` into a `.wasm`, failing with something actionable.
///
/// "wat2wasm failed" on its own is not a diagnosis. It is what CI reported for
/// eleven tests at once, against a `.wat` file that was perfectly valid, because
/// `npx --no-install` downloads nothing and the runner had no `wabt` installed.
/// The compiler was being blamed for a missing dev dependency, and the only way
/// to tell those apart is to show what the assembler actually said.
fn assemble_wat(wat: &std::path::Path, wasm: &std::path::Path) {
    let output = Command::new("npx")
        .args(["--no-install", "wat2wasm"])
        .arg(wat)
        .arg("-o")
        .arg(wasm)
        .output()
        .expect("could not run `npx`; Node has to be installed and on PATH");

    assert!(
        output.status.success(),
        "wat2wasm could not assemble {wat:?}.\n  exit status: {}\n  stdout: {}\n  stderr: {}\n\
         If that says wat2wasm is not installed, this is a missing dependency and \
         not a bad module: run `npm install --no-save wabt`.",
        output.status,
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim(),
    );
}

/// Compile the flagship example and encode it to wasm, returning the wasm path.
fn build_flagship_wasm() -> PathBuf {
    FLAGSHIP_WASM.get_or_init(compile_flagship_wasm).clone()
}

fn compile_flagship_wasm() -> PathBuf {
    ensure_compiler();

    let source = repo_root().join("examples/ai_transaction_approval.ax");
    let status = Command::new(compiler_bin())
        .arg(&source)
        .output()
        .expect("run the compiler on the flagship example");
    assert!(
        status.status.success(),
        "compiling the flagship example failed:\n{}",
        String::from_utf8_lossy(&status.stdout)
    );

    let wat = source.with_extension("wat");
    let wasm = std::env::temp_dir().join(format!(
        "astrixa_ai_provider_flagship_{}.wasm",
        std::process::id()
    ));

    assemble_wat(&wat, &wasm);

    wasm
}

/// What a runtime run produced.
///
/// The two streams are searched differently on purpose. Program output and the
/// provider banner go to stdout, so those assertions read `stdout` and would
/// catch a runtime that answered on the wrong stream. The interesting failures
/// are thrown out of a host function, and those the runtime reports on stderr,
/// so failure assertions read `all` - a test that looked only at stdout would
/// pass against a build that had in fact errored.
struct RunOutput {
    status_success: bool,
    stdout: String,
    all: String,
}

fn run_runtime(runtime: &str, wasm: &Path, env: &[(&str, &str)]) -> RunOutput {
    let script = repo_root().join(format!("runtime/{runtime}"));
    assert!(script.exists(), "runtime script missing: {script:?}");

    let mut command = Command::new("node");
    command.arg(&script).arg(wasm);
    for (key, value) in env {
        command.env(key, value);
    }

    let output = command.output().expect("run the ASTRIXA runtime");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    RunOutput {
        status_success: output.status.success(),
        all: format!("{stdout}{stderr}"),
        stdout,
    }
}

#[test]
fn without_a_provider_the_runtime_says_its_answers_are_local() {
    // The default has to keep working offline, and it has to be legible: a
    // transcript that does not say where an answer came from cannot later be
    // used to tell a model's verdict from a constant.
    let wasm = build_flagship_wasm();
    let run = run_runtime("run.js", &wasm, &[]);

    assert!(run.status_success, "runtime failed:\n{}", run.all);
    assert!(
        run.stdout.contains("AI provider: mock"),
        "the runtime should name the mock as the source of AI answers:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("AI risk assessment: positive"),
        "the mock label is unchanged, so the example still approves:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("Decision: APPROVE"),
        "expected the unchanged approval path:\n{}",
        run.stdout
    );
}

#[test]
fn the_mock_label_can_be_changed_to_reach_the_rejection_path() {
    // Without a provider, the rejection path was unreachable: the mock always
    // said "positive", so the example printed APPROVE or failed. This is the
    // knob that makes the other branch runnable.
    let wasm = build_flagship_wasm();
    let run = run_runtime("run.js", &wasm, &[("ASTRIXA_AI_MOCK_CLASSIFY", "negative")]);

    assert!(run.status_success, "runtime failed:\n{}", run.all);
    assert!(
        run.stdout.contains("AI risk assessment: negative"),
        "the configured mock label should be what the program sees:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("Approval score: 60"),
        "a negative verdict should cost 30 points:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("Decision: REJECT"),
        "expected the rejection path:\n{}",
        run.stdout
    );
}

#[test]
fn a_live_provider_decides_the_outcome() {
    // The point of the whole exercise: with a provider configured, the verdict
    // the model gave is what the decision follows. Holding the example fixed and
    // changing only the stub's answer is what makes this a test of the wiring
    // rather than of a transcript.
    let wasm = build_flagship_wasm();

    for (label, score, decision) in [
        ("positive", "90", "APPROVE"),
        ("negative", "60", "REJECT"),
        ("neutral", "60", "REJECT"),
    ] {
        let stub = StubProvider::start(label);
        let run = run_runtime(
            "run.js",
            &wasm,
            &[
                ("ASTRIXA_AI_API_KEY", "test-key"),
                ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
            ],
        );

        assert!(run.status_success, "runtime failed:\n{}", run.all);
        assert!(
            run.stdout.contains(&format!("AI risk assessment: {label}")),
            "the model's label should reach the program, got {label}:\n{}",
            run.stdout
        );
        assert!(
            run.stdout.contains(&format!("Approval score: {score}")),
            "score should follow the label {label}:\n{}",
            run.stdout
        );
        assert!(
            run.stdout.contains(&format!("Decision: {decision}")),
            "decision should follow the label {label}:\n{}",
            run.stdout
        );
    }
}

#[test]
fn a_live_provider_answers_generation_and_embeddings_too() {
    // The other two builtins take the same path, so they are checked against the
    // stub directly rather than through a program.
    let stub =
        StubProvider::start_with_args(&["--generate", "a live answer", "--embed", "0.5, 0.25"]);

    let source = repo_root().join("examples/ai.ax");
    let status = Command::new(compiler_bin())
        .arg(&source)
        .output()
        .expect("compile the AI example");
    assert!(status.status.success(), "compiling examples/ai.ax failed");

    let wat = source.with_extension("wat");
    let wasm = std::env::temp_dir().join("astrixa_ai_provider_ai_example.wasm");
    assemble_wat(&wat, &wasm);

    let run = run_runtime(
        "run.js",
        &wasm,
        &[
            ("ASTRIXA_AI_API_KEY", "test-key"),
            ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
        ],
    );

    assert!(run.status_success, "runtime failed:\n{}", run.all);
    assert!(
        run.stdout.contains("a live answer"),
        "the generated text should come from the provider:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("[0.5, 0.25]"),
        "the embedding should come from the provider:\n{}",
        run.stdout
    );
}

#[test]
fn a_configured_provider_that_fails_never_falls_back_to_the_mock() {
    // The most important test here. A silent fallback is the worst failure this
    // feature could have: the workflow would approve a transaction on a verdict
    // this process invented, and the transcript would be indistinguishable from
    // one that consulted a model. So a provider that is configured and cannot
    // answer must fail the run.
    let wasm = build_flagship_wasm();
    let stub = StubProvider::start_with_args(&["--fail-with", "401"]);

    let run = run_runtime(
        "run.js",
        &wasm,
        &[
            ("ASTRIXA_AI_API_KEY", "test-key"),
            ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
        ],
    );

    assert!(
        !run.status_success,
        "a rejected provider should fail the run, not fall back:\n{}",
        run.stdout
    );
    assert!(
        run.all.contains("401"),
        "the provider's status should be reported so the failure is diagnosable:\n{}",
        run.all
    );
    assert!(
        !run.all.contains("Decision: APPROVE"),
        "nothing may be decided on a fabricated verdict:\n{}",
        run.stdout
    );
    assert!(
        !run.all.contains("Decision: REJECT"),
        "nothing may be decided on a fabricated verdict:\n{}",
        run.stdout
    );
}

#[test]
fn an_unreachable_provider_never_falls_back_to_the_mock() {
    // The other shape of failure: nothing is listening on the port at all.
    let wasm = build_flagship_wasm();
    // Released rather than held open, so the connection is *refused* and the
    // runtime fails at once. Holding it open would let the connection succeed
    // and then hang until curl timed out, which is a different failure and a
    // much slower test.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
    let unused_port = listener.local_addr().expect("read the bound port").port();
    drop(listener);

    let run = run_runtime(
        "run.js",
        &wasm,
        &[
            ("ASTRIXA_AI_API_KEY", "test-key"),
            (
                "ASTRIXA_AI_BASE_URL",
                &format!("http://127.0.0.1:{unused_port}/v1"),
            ),
        ],
    );

    assert!(
        !run.status_success,
        "an unreachable provider should fail the run:\n{}",
        run.stdout
    );
    assert!(
        !run.all.contains("Decision: "),
        "no decision may be reported when the provider never answered:\n{}",
        run.stdout
    );
}

#[test]
fn a_provider_error_does_not_print_the_api_key() {
    // The error is shown to whoever ran the program, and the request headers go
    // through a subprocess. A key in a log is a key in a shell history and in
    // whatever captures CI output.
    let wasm = build_flagship_wasm();
    let stub = StubProvider::start_with_args(&["--fail-with", "401"]);

    let run = run_runtime(
        "run.js",
        &wasm,
        &[
            ("ASTRIXA_AI_API_KEY", "sk-do-not-log-this-secret"),
            ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
        ],
    );

    assert!(
        !run.all.contains("sk-do-not-log-this-secret"),
        "the API key appeared in the runtime output:\n{}",
        run.stdout
    );
}

#[test]
fn a_classifier_answer_outside_the_configured_labels_is_an_error() {
    // `ai.classify` is compared against a literal in the language, so an answer
    // the program cannot interpret would take the other branch of that
    // comparison and produce a plausible-looking decision that means nothing.
    // The stub is told to answer "positive" while the runtime is told to expect
    // a different vocabulary.
    let wasm = build_flagship_wasm();
    let stub = StubProvider::start("positive");

    let run = run_runtime(
        "run.js",
        &wasm,
        &[
            ("ASTRIXA_AI_API_KEY", "test-key"),
            ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
            ("ASTRIXA_AI_CLASSIFY_LABELS", "safe,risky"),
        ],
    );

    assert!(
        !run.status_success,
        "an off-label answer should fail the run:\n{}",
        run.stdout
    );
    assert!(
        run.all.contains("not one of"),
        "the error should say which labels were expected:\n{}",
        run.all
    );
    assert!(
        !run.all.contains("Decision: "),
        "no decision may be reported from an unusable verdict:\n{}",
        run.stdout
    );
}

#[test]
fn the_secure_runtime_denies_a_live_provider_without_net_http() {
    // Outbound network is a capability this runtime already declared and never
    // used. A hosted model is the reason it exists, so a module that cannot
    // reach the network must not be able to make the runtime do it, however the
    // provider happens to be configured.
    let wasm = build_flagship_wasm();
    let stub = StubProvider::start("negative");

    let run = run_runtime(
        "run_secure.js",
        &wasm,
        &[
            ("ASTRIXA_AI_API_KEY", "test-key"),
            ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
        ],
    );

    assert!(
        !run.status_success,
        "a live call without net.http should be refused:\n{}",
        run.stdout
    );
    assert!(
        run.all.contains("net.http"),
        "the refusal should name the capability:\n{}",
        run.all
    );
    assert!(
        !run.all.contains("Decision: "),
        "no decision may be reported when the call was refused:\n{}",
        run.stdout
    );
}

#[test]
fn the_secure_runtime_allows_a_live_provider_with_net_http() {
    // The counterpart: granting the capability is enough, and the same decision
    // the open runtime reached is reached here.
    let wasm = build_flagship_wasm();
    let stub = StubProvider::start("negative");

    let run = run_runtime(
        "run_secure.js",
        &wasm,
        &[
            ("ASTRIXA_ALLOW_NETWORK", "1"),
            ("ASTRIXA_AI_API_KEY", "test-key"),
            ("ASTRIXA_AI_BASE_URL", &stub.base_url()),
        ],
    );

    assert!(run.status_success, "runtime failed:\n{}", run.all);
    assert!(
        run.stdout.contains("AI risk assessment: negative"),
        "the model's label should reach the program:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("Decision: REJECT"),
        "the decision should follow the model:\n{}",
        run.stdout
    );
}

#[test]
fn the_secure_runtime_needs_no_capability_for_a_local_provider() {
    // The default must not become a network operation. A program with no
    // provider configured answers from this process and needs nothing granted,
    // which is what keeps the documented one-command setup working.
    let wasm = build_flagship_wasm();
    let run = run_runtime("run_secure.js", &wasm, &[]);

    assert!(run.status_success, "runtime failed:\n{}", run.all);
    assert!(
        run.stdout.contains("AI provider: mock"),
        "no provider was configured, so answers are local:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("Decision: APPROVE"),
        "expected the unchanged approval path:\n{}",
        run.stdout
    );
}
