use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn e2e_ai_transaction_approval_workflow() {
    let example_src =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/ai_transaction_approval.ax");

    let mut temp_src = std::env::temp_dir();
    temp_src.push("astrixa_e2e_example.ax");
    fs::copy(&example_src, &temp_src).expect("copy example source to temp");

    let mut bin_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    bin_path.push("target");
    bin_path.push("debug");
    bin_path.push(if cfg!(windows) {
        "astrixa.exe"
    } else {
        "astrixa"
    });

    if !bin_path.exists() {
        let build_status = Command::new("cargo")
            .args(["build", "--bin", "astrixa"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("failed to run cargo build for astrixa");
        assert!(build_status.success(), "cargo build failed");
    }

    let output = Command::new(bin_path)
        .arg(&temp_src)
        .output()
        .expect("run astrixa compiler on temp example source");

    assert!(output.status.success(), "compiler did not exit cleanly");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("✅ Parsing successful"));
    assert!(stdout.contains("✅ Type check passed"));

    let wat_path = temp_src.with_extension("wat");
    assert!(wat_path.exists(), "WAT output file should be generated");

    let wat_text = fs::read_to_string(&wat_path).expect("read generated WAT file");
    assert!(wat_text.contains("Decision: APPROVE"));
    assert!(wat_text.contains("Decision: REJECT"));

    let _ = fs::remove_file(&wat_path);
    let _ = fs::remove_file(&temp_src);
}
