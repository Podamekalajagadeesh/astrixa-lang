use std::path::PathBuf;
use std::process::Command;

#[test]
fn runs_primary_example_quickstart_script() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf();
    let script_path = repo_root.join("scripts/run_primary_example.sh");

    let output = Command::new("bash")
        .arg(&script_path)
        .current_dir(&repo_root)
        .output()
        .expect("should run quickstart script");

    assert!(
        output.status.success(),
        "quickstart script failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Primary example workflow"));
}
