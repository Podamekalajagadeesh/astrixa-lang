use std::path::PathBuf;
use std::process::Command;

#[test]
fn validates_primary_example_workflow() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf();
    let script_path = repo_root.join("scripts/validate_example.sh");

    let output = Command::new("bash")
        .arg(&script_path)
        .current_dir(&repo_root)
        .output()
        .expect("should run validation script");

    assert!(
        output.status.success(),
        "validation script failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
