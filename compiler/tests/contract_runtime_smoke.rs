use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn contract_runner_executes_ledger_methods_with_persisted_state() {
    if !node_available() {
        eprintln!("skipping: node not available");
        return;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let state = std::env::temp_dir().join(format!("astrixa_ledger_state_{nonce}.json"));
    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "examples/astrixcoin_ledger.wat",
            "Ledger.init",
            "[]",
            "--state",
            state.to_str().unwrap(),
            "--abi",
            "examples/astrixcoin_ledger.abi.json",
            "--context",
            "{\"sender\":1}",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run init");
    assert!(
        out.status.success(),
        "init failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "examples/astrixcoin_ledger.wat",
            "Ledger.mint",
            "[7,42]",
            "--state",
            state.to_str().unwrap(),
            "--abi",
            "examples/astrixcoin_ledger.abi.json",
            "--context",
            "{\"sender\":1}",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run mint");
    assert!(
        out.status.success(),
        "mint failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "examples/astrixcoin_ledger.wat",
            "Ledger.balance_of",
            "[7]",
            "--state",
            state.to_str().unwrap(),
            "--abi",
            "examples/astrixcoin_ledger.abi.json",
            "--context",
            "{\"sender\":1}",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run balance_of");
    assert!(
        out.status.success(),
        "balance_of failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"result\": 42"),
        "expected result 42, got: {stdout}"
    );
    let state_json = fs::read_to_string(&state).unwrap();
    assert!(state_json.contains("\"owner\": 1"), "state: {state_json}");

    // selector dispatch should resolve to same method
    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "examples/astrixcoin_ledger.wat",
            "0x3ae2930c",
            "[7]",
            "--state",
            state.to_str().unwrap(),
            "--abi",
            "examples/astrixcoin_ledger.abi.json",
            "--context",
            "{\"sender\":1}",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run selector");
    assert!(
        out.status.success(),
        "selector call failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"result\": 42"),
        "expected selector result 42, got: {stdout}"
    );
    assert!(
        stdout.contains("\"method\": \"balance_of\""),
        "expected resolved method name, got: {stdout}"
    );

    // batch exec mode (tx-like sequence)
    let nonce2 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let txs = std::env::temp_dir().join(format!("astrixa_ledger_txs_{nonce2}.json"));
    fs::write(
        &txs,
        r#"[
      {"method":"init","args":[],"context":{"sender":1}},
      {"method":"mint","args":[7,42],"context":{"sender":1}},
      {"method":"balance_of","args":[7],"context":{"sender":1}}
    ]"#,
    )
    .unwrap();
    let state2 = std::env::temp_dir().join(format!("astrixa_ledger_state2_{nonce2}.json"));
    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "exec",
            "examples/astrixcoin_ledger.ax",
            "--txs",
            txs.to_str().unwrap(),
            "--state",
            state2.to_str().unwrap(),
            "--quiet",
            "true",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run exec");
    assert!(
        out.status.success(),
        "exec failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"ok\": true"), "exec not ok: {stdout}");
    assert!(
        stdout.contains("\"result\": 42"),
        "exec missing final result: {stdout}"
    );

    // dry-run exec should not persist state file
    let txs_dry = std::env::temp_dir().join(format!("astrixa_ledger_txs_dry_{nonce2}.json"));
    fs::write(
        &txs_dry,
        r#"[
      {"method":"init","args":[],"context":{"sender":1}},
      {"method":"mint","args":[7,42],"context":{"sender":1}},
      {"method":"balance_of","args":[7],"context":{"sender":1}}
    ]"#,
    )
    .unwrap();
    let state_dry = std::env::temp_dir().join(format!("astrixa_ledger_state_dry_{nonce2}.json"));
    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "exec",
            "examples/astrixcoin_ledger.ax",
            "--txs",
            txs_dry.to_str().unwrap(),
            "--state",
            state_dry.to_str().unwrap(),
            "--dry-run",
            "true",
            "--quiet",
            "true",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run exec dry-run");
    assert!(
        out.status.success(),
        "dry-run failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"result_formatted\": 42") || stdout.contains("\"result\": 42"),
        "dry-run missing result: {stdout}"
    );
    assert!(!state_dry.exists(), "dry-run should not write state file");

    // wallet example: internal method call + gas_charge
    let wallet_txs = std::env::temp_dir().join(format!("astrixa_wallet_txs_{nonce2}.json"));
    fs::write(
        &wallet_txs,
        r#"[
      {"method":"init","args":[],"context":{"sender":1}},
      {"method":"spend","args":[5],"context":{"sender":1}},
      {"method":"get_spent","args":[],"context":{"sender":1}}
    ]"#,
    )
    .unwrap();
    let wallet_state = std::env::temp_dir().join(format!("astrixa_wallet_state_{nonce2}.json"));
    let out = Command::new("node")
        .args([
            "runtime/run_contract.js",
            "exec",
            "examples/astrixcoin_wallet.ax",
            "--txs",
            wallet_txs.to_str().unwrap(),
            "--state",
            wallet_state.to_str().unwrap(),
            "--quiet",
            "true",
        ])
        .current_dir(
            env!("CARGO_MANIFEST_DIR")
                .rsplit_once("/compiler")
                .unwrap()
                .0,
        )
        .output()
        .expect("run wallet exec");
    assert!(
        out.status.success(),
        "wallet exec failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"result_formatted\": 5") || stdout.contains("\"result\": 5"),
        "wallet missing result: {stdout}"
    );
    assert!(stdout.contains("\"tx_hash\":"), "missing tx_hash: {stdout}");
}
