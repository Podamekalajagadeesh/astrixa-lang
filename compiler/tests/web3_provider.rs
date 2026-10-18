//! Tests for the live Web3 provider path.
//!
//! The `web3.*` builtins used to return constants from the runtime process: a
//! fixed address, a SHA-256 standing in for a signature, one ETH, a random
//! transaction hash. A program printed one of those and the transcript was
//! indistinguishable from one that had reached a chain, which for a language
//! whose stated purpose is auditable workflows is the specific failure worth
//! spending a release on.
//!
//! These tests pin the behaviour that replaced it, using a stub JSON-RPC server
//! on localhost rather than a real node, so they need no chain and no outbound
//! network.
//!
//! The property under test throughout is the same one `ai_provider.rs` uses: an
//! answer reaches the program from where the runtime says it did. A test that ran
//! the provider once and compared a transcript would pass just as well against
//! the old constants, so each one varies what the "chain" says and requires the
//! program's output to follow.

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

/// A stub JSON-RPC node, killed when it goes out of scope.
struct StubNode {
    child: Child,
    port: u16,
    ready_file: PathBuf,
}

impl StubNode {
    /// Start one, with the given extra command-line arguments.
    ///
    /// Port 0 lets the OS pick a free port at bind time, and the stub reports the
    /// port it actually got through a ready file. Guessing one — bind an ephemeral
    /// port, read it, release it, then hand it to the stub — leaves a window in
    /// which something else takes it, and the stub then never reports itself
    /// listening. That failed about one run in four for the AI stub.
    fn start(extra: &[&str]) -> StubNode {
        let sequence = STUB_SEQUENCE.fetch_add(1, Ordering::SeqCst);
        let unique = format!(
            "astrixa_stub_eth_{}_{sequence}_{}",
            std::process::id(),
            extra.join("_").replace([' ', '/', ':'], "_")
        );
        let ready_file = std::env::temp_dir().join(format!("{unique}.ready"));
        let _ = fs::remove_file(&ready_file);

        let script = repo_root().join("runtime/test_support/stub_eth_rpc.js");
        assert!(script.exists(), "stub node script missing: {script:?}");

        let child = Command::new("node")
            .arg(&script)
            .arg("--port")
            .arg("0")
            .arg("--ready-file")
            .arg(&*ready_file.to_string_lossy())
            .args(extra)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn the stub node");

        let mut stub = StubNode {
            child,
            port: 0,
            ready_file,
        };
        stub.port = stub.wait_until_listening();
        stub
    }

    /// Wait for the stub to bind, and return the port it actually got.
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
        panic!("the stub node never reported that it was listening");
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for StubNode {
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

/// Assemble a `.wat` into a `.wasm`, failing with something actionable.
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

/// A program that reads every value the provider can answer, compiled once.
///
/// The same shape for every test, so the only thing that varies is what the stub
/// says — which is what makes each assertion mean something.
///
/// The address is text, and an empty one is how "no address given" is spelled:
/// `web3_provider.js` does `who || this.wallet()`, so an empty address asks for
/// the node's own account. This probe used to write `web3.balance(0)`, relying
/// on the runtime mapping pointer `0` to the empty address — an integer where
/// the builtin takes an address, which the type checker now refuses.
const PROBE: &str = r#"
fn main {
  println(web3.wallet())
  println(web3.balance(""))
  println(web3.keccak("hello"))
  println(web3.send("transfer 1 ETH"))
}
"#;

static PROBE_WASM: OnceLock<PathBuf> = OnceLock::new();

fn probe_wasm() -> PathBuf {
    PROBE_WASM
        .get_or_init(|| {
            ensure_compiler();

            let source =
                std::env::temp_dir().join(format!("astrixa_web3_probe_{}.ax", std::process::id()));
            fs::write(&source, PROBE).expect("write the probe program");

            let status = Command::new(compiler_bin())
                .arg(&source)
                .output()
                .expect("run the compiler on the probe program");
            assert!(
                status.status.success(),
                "compiling the probe failed:\n{}",
                String::from_utf8_lossy(&status.stdout)
            );

            let wat = source.with_extension("wat");
            let wasm = source.with_extension("wasm");
            assemble_wat(&wat, &wasm);
            wasm
        })
        .clone()
}

/// What a runtime run produced.
///
/// Both streams are searched for failures. The interesting failures are thrown
/// out of a host function and reported on stderr, so a test that looked only at
/// stdout would pass against a build that had in fact errored.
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

/// Every value the probe printed, one per line, with the runtime's own lines
/// removed. So a test asserts on what the *program* said, not on what the
/// provider announced.
fn printed_values(stdout: &str) -> Vec<String> {
    let mut values = Vec::new();
    for line in stdout.lines() {
        // The prefixes are checked on the *raw* line. Trimming first would strip
        // the three spaces the secure runtime indents its banner with, and those
        // lines would then be indistinguishable from program output - which is
        // how "Capabilities: io.print, web3" ended up asserted on as a balance.
        if line.starts_with(' ')
            || line.starts_with('\t')
            || line.starts_with('🚀')
            || line.starts_with('🔒')
            || line.starts_with('🧠')
            || line.starts_with('🔗')
            || line.starts_with("Capabilities:")
            || line.starts_with("✅")
            || line.starts_with("❌")
            || line.starts_with('⚠')
            || line.trim().is_empty()
            || line.contains("provider")
        {
            continue;
        }
        values.push(line.trim().to_string());
    }
    values
}

#[test]
fn without_an_endpoint_the_runtime_says_the_values_are_local() {
    // The whole point, as one assertion: nothing is configured, so the transcript
    // has to say the answers are constants. Before this, a program printing a
    // balance produced a transcript that looked like a chain's.
    let out = run_runtime("run.js", &probe_wasm(), &[]);
    assert!(
        out.status_success,
        "the local run should succeed:\n{}",
        out.all
    );

    assert!(
        out.stdout.contains("Web3 provider: local"),
        "the runtime must name where chain answers come from:\n{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("no ASTRIXA_WEB3_RPC_URL set"),
        "and say that no endpoint was configured:\n{}",
        out.stdout
    );
}

#[test]
fn the_banner_names_the_functions_that_cannot_be_live() {
    // `web3.verify` has no node equivalent — verifying a signature is
    // secp256k1 ecrecover, which JSON-RPC does not expose. Reporting it as part
    // of "live" would be the one fabricated answer this exists to prevent.
    let out = run_runtime("run.js", &probe_wasm(), &[]);
    assert!(
        out.stdout.contains("local regardless of mode: web3.verify"),
        "the banner must say verify is local in both modes:\n{}",
        out.stdout
    );
}

#[test]
fn a_live_endpoint_is_named_in_the_banner() {
    let stub = StubNode::start(&[]);
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &stub.url())],
    );
    assert!(
        out.stdout.contains("Web3 provider: live"),
        "a configured endpoint must be announced as live:\n{}",
        out.stdout
    );
    assert!(
        out.stdout.contains(&stub.url()),
        "and the banner should name the endpoint, so a transcript records which one:\n{}",
        out.stdout
    );
}

#[test]
fn a_balance_comes_from_the_node_and_follows_what_it_reports() {
    // Two different balances from the same program. A transcript comparison alone
    // would pass against the old hardcoded one ETH; requiring the program's
    // number to follow the node's is what makes this a test of the provider.
    let low = StubNode::start(&["--balance", "0x2a"]);
    let high = StubNode::start(&["--balance", "0x64"]);

    let low_out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &low.url())],
    );
    let high_out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &high.url())],
    );

    assert!(low_out.status_success, "{}", low_out.all);
    assert!(high_out.status_success, "{}", high_out.all);

    let low_values = printed_values(&low_out.stdout);
    let high_values = printed_values(&high_out.stdout);

    // The balance is the second thing the probe prints.
    assert_eq!(
        low_values.get(1).map(String::as_str),
        Some("42"),
        "0x2a should reach the program as 42: {low_values:?}"
    );
    assert_eq!(
        high_values.get(1).map(String::as_str),
        Some("100"),
        "0x64 should reach the program as 100: {high_values:?}"
    );
}

#[test]
fn a_wallet_address_comes_from_the_node() {
    let stub = StubNode::start(&["--account", "0xabc0000000000000000000000000000000000001"]);
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &stub.url())],
    );
    let values = printed_values(&out.stdout);
    assert_eq!(
        values.first().map(String::as_str),
        Some("0xabc0000000000000000000000000000000000001"),
        "the node's account should reach the program: {values:?}"
    );
}

#[test]
fn a_transaction_hash_comes_from_the_node() {
    // `web3.send` is the one with real consequences, so it is worth pinning: the
    // hash a program prints has to be the node's, not a local random value. A
    // random local hash would differ on every run and this would never pass.
    let stub = StubNode::start(&[
        "--send-hash",
        "0xfeed00000000000000000000000000000000000000000000000000000000001",
    ]);
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &stub.url())],
    );
    let values = printed_values(&out.stdout);
    assert_eq!(
        values.get(3).map(String::as_str),
        Some("0xfeed00000000000000000000000000000000000000000000000000000000001"),
        "the node's transaction hash should reach the program: {values:?}"
    );
}

#[test]
fn keccak_is_real_keccak_from_a_node_and_says_which_it_was() {
    // In live mode the answer is `web3_sha3`, which is genuine Keccak-256. The
    // local answer is SHA3-256, which is a different function - the padding
    // differs - so a local hash will not match a chain's. The runtime says so
    // when it uses the approximation, and stays quiet when it does not.
    let stub = StubNode::start(&[]);

    let live = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &stub.url())],
    );
    assert!(
        !live.all.contains("local approximation"),
        "a live keccak is real Keccak-256 and must not warn that it is approximating:\n{}",
        live.all
    );

    let local = run_runtime("run.js", &probe_wasm(), &[]);
    assert!(
        local.all.contains("local approximation") && local.all.contains("not Keccak-256"),
        "a local keccak must say it is not Keccak-256:\n{}",
        local.all
    );
}

#[test]
fn an_unreachable_endpoint_is_an_error_and_never_a_local_answer() {
    // The property the whole module exists for. A silent fallback would let a
    // workflow approve a transaction against a fabricated balance, and the
    // transcript would look exactly like one that reached a node.
    //
    // Port 1 has nothing listening on it, so this needs no stub and cannot race.
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", "http://127.0.0.1:1")],
    );

    assert!(
        !out.status_success,
        "a configured but unreachable endpoint must fail the program:\n{}",
        out.all
    );
    assert!(
        !out.all
            .contains("0x742d35Cc6634C0532925a3b844Bc9e7595f0bEb5"),
        "the local address must not be handed back as a fallback:\n{}",
        out.all
    );
    assert!(
        out.all.contains("Web3ProviderError") || out.all.contains("failed"),
        "and the failure should name the provider:\n{}",
        out.all
    );
}

#[test]
fn a_node_that_refuses_the_call_is_an_error_and_not_a_local_answer() {
    // A JSON-RPC error is a different code path from a transport failure: the
    // node was reached and understood, and refused. Both have to fail, and a
    // fallback in either would be the same fabrication.
    let stub = StubNode::start(&["--rpc-error", "insufficient funds"]);
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &stub.url())],
    );

    assert!(
        !out.status_success,
        "a node that refuses must fail the program:\n{}",
        out.all
    );
    assert!(
        out.all.contains("insufficient funds"),
        "the node's reason should be reported:\n{}",
        out.all
    );
    assert!(
        !out.all
            .contains("0x742d35Cc6634C0532925a3b844Bc9e7595f0bEb5"),
        "the local address must not be handed back as a fallback:\n{}",
        out.all
    );
}

#[test]
fn a_balance_that_does_not_fit_is_truncated_and_announced() {
    // A balance is 256-bit wei and the builtin returns one i32. Silently keeping
    // the low bits produces a number that looks like a balance and is not, and a
    // program comparing it against a limit would be reasoning about the wrong
    // value. The runtime says so.
    let stub = StubNode::start(&["--balance", "0xde0b6b3a7640000"]); // 1 ETH
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_RPC_URL", &stub.url())],
    );

    assert!(
        out.status_success,
        "a balance too large to return is truncated, not refused:\n{}",
        out.all
    );
    assert!(
        out.all.contains("does not fit") && out.all.contains("32-bit"),
        "the truncation must be announced with the reason:\n{}",
        out.all
    );
    assert!(
        out.all
            .contains("is not a comparison against the account's balance"),
        "and the runtime must say what a truncated balance may not be used for:\n{}",
        out.all
    );
}

#[test]
fn the_secure_runtime_refuses_a_live_call_without_net_http() {
    // Default-deny, and specifically: the refusal happens at the call rather than
    // by quietly answering from the local constants. A program handed a live
    // provider and denied the capability must fail, not be given a mock.
    let stub = StubNode::start(&[]);
    let out = run_runtime(
        "run_secure.js",
        &probe_wasm(),
        &[
            ("ASTRIXA_ALLOW_WEB3", "1"),
            ("ASTRIXA_WEB3_RPC_URL", &stub.url()),
        ],
    );

    assert!(
        out.all.contains("denied") && out.all.contains("net.http"),
        "a live Web3 call must be denied without net.http:\n{}",
        out.all
    );
    assert!(
        !out.all
            .contains("0x1111111111111111111111111111111111111111"),
        "and must not reach the node anyway:\n{}",
        out.all
    );
}

#[test]
fn the_secure_runtime_allows_a_live_call_with_net_http() {
    let stub = StubNode::start(&["--balance", "0x2a"]);
    let out = run_runtime(
        "run_secure.js",
        &probe_wasm(),
        &[
            ("ASTRIXA_ALLOW_WEB3", "1"),
            ("ASTRIXA_ALLOW_NETWORK", "1"),
            ("ASTRIXA_WEB3_RPC_URL", &stub.url()),
        ],
    );

    assert!(out.status_success, "{}", out.all);
    let values = printed_values(&out.stdout);
    assert_eq!(
        values.get(1).map(String::as_str),
        Some("42"),
        "the node's balance should reach the program: {values:?}"
    );
}

#[test]
fn the_secure_runtime_still_denies_web3_without_the_web3_capability() {
    // The capability check is the secure runtime's own job, and routing through
    // a provider is no reason to stop asking whether a program is allowed to.
    let out = run_runtime("run_secure.js", &probe_wasm(), &[]);
    assert!(
        out.all.contains("denied") && out.all.contains("web3"),
        "web3 must be denied by default:\n{}",
        out.all
    );
}

#[test]
fn a_local_value_is_unchanged_by_the_stub_being_configurable() {
    // The knobs that make the paths reachable without a node: a different local
    // balance has to change what the program prints, or the local provider is
    // not actually configurable and the counterfactual tests are not possible.
    let out = run_runtime(
        "run.js",
        &probe_wasm(),
        &[("ASTRIXA_WEB3_MOCK_BALANCE", "777")],
    );
    assert!(out.status_success, "{}", out.all);

    let values = printed_values(&out.stdout);
    assert_eq!(
        values.get(1).map(String::as_str),
        Some("777"),
        "the local balance override should reach the program: {values:?}"
    );
}

#[test]
fn verify_cannot_be_called_and_the_compiler_says_why() {
    // `web3.verify` is refused, and **the reason it is refused is not the reason it
    // used to be** — which this test asserts on, because a diagnostic that gives a
    // reason that has stopped being true is worse than no diagnostic.
    //
    // It was refused for a calling-convention reason. A message and a signature are
    // both strings, a string *literal* pushed a `(ptr, len)` pair and a host-returned
    // string pushed one NUL-terminated pointer, and no import signature accepted
    // both — so the operand count depended on which the program passed and neither
    // combination matched:
    //
    //     type mismatch in call, expected [i32, i32, i32, i32] but got [i32, i32, i32]
    //
    // RFC 0009 removed that. A literal is stored NUL-terminated, so both are one
    // pointer, two parameters accept either, and the arguments would pass through
    // fine. The refusal stands on a different ground: verifying a signature is
    // secp256k1 `ecrecover`, JSON-RPC does not expose it, and there is no host call
    // to make. `personal_sign` signs; nothing verifies.
    //
    // The secure runtime's version used to return 1 for *every* input, which told
    // a program its signature was valid when nothing had been verified. That is the
    // failure this whole change exists to remove.
    let source =
        std::env::temp_dir().join(format!("astrixa_web3_verify_{}.ax", std::process::id()));
    fs::write(
        &source,
        r#"
fn main {
  let sig = web3.sign("hello")
  println(web3.verify("hello", sig))
}
"#,
    )
    .expect("write the verify program");

    ensure_compiler();
    let output = Command::new(compiler_bin())
        .arg(&source)
        .output()
        .expect("run the compiler");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    assert!(
        !output.status.success(),
        "calling web3.verify must be refused, not compiled to a module that will not load:\n{all}"
    );
    assert!(
        all.contains("'web3.verify' cannot be called"),
        "and the refusal has to name the function:\n{all}"
    );
    assert!(
        all.contains("ecrecover"),
        "and give the real reason, which is a missing primitive rather than a calling \
         convention. RFC 0009 made both arguments one pointer, so the old reason - no \
         import signature accepts both - is no longer true and must not be quoted:\n{all}"
    );
    assert!(
        !all.contains("no single import signature accepts both"),
        "the stale representation reason must be gone from the message entirely:\n{all}"
    );
}
