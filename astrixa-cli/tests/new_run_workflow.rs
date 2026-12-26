use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static SCRATCH_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after UNIX epoch")
            .as_nanos();
        let sequence = SCRATCH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "astrixa_cli_new_run_{}_{}_{}",
            std::process::id(),
            nonce,
            sequence
        ));
        fs::create_dir(&path).expect("create isolated CLI test directory");
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_no_temporary_runners(build_dir: &Path) {
    let remaining = fs::read_dir(build_dir)
        .expect("read build directory")
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".astrixa-runner-")
        })
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    assert!(
        remaining.is_empty(),
        "temporary runner files remain: {remaining:?}"
    );
}

#[test]
fn new_default_project_runs_without_project_npm_dependencies() {
    let scratch = ScratchDir::new();
    let cli = env!("CARGO_BIN_EXE_astrixa");

    let create = Command::new(cli)
        .args(["new", "hello"])
        .current_dir(scratch.path())
        .output()
        .expect("run astrixa new");
    assert!(
        create.status.success(),
        "new failed:\n{}",
        String::from_utf8_lossy(&create.stderr)
    );

    let project = scratch.path().join("hello");
    let build_dir = project.join("build");
    fs::create_dir_all(&build_dir).expect("create project build directory");
    let user_file = build_dir.join("_run_ephemeral.js");
    fs::write(&user_file, "user-owned content").expect("write user-owned project file");

    let run = Command::new(cli)
        .arg("run")
        .current_dir(&project)
        .output()
        .expect("run astrixa run");
    assert!(
        run.status.success(),
        "run failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("Hello, ASTRIXA!"), "{stdout}");
    assert!(
        stdout.contains("Welcome to modern programming!"),
        "{stdout}"
    );
    assert_eq!(
        fs::read_to_string(user_file).expect("read user-owned project file"),
        "user-owned content"
    );
    assert_no_temporary_runners(&build_dir);
}

#[test]
fn run_explains_how_to_install_missing_node() {
    let scratch = ScratchDir::new();
    let cli = env!("CARGO_BIN_EXE_astrixa");
    let empty_path = scratch.path().join("empty-path");
    fs::create_dir(&empty_path).expect("create isolated empty PATH");

    let create = Command::new(cli)
        .args(["new", "hello"])
        .current_dir(scratch.path())
        .output()
        .expect("run astrixa new");
    assert!(create.status.success());

    let run = Command::new(cli)
        .arg("run")
        .current_dir(scratch.path().join("hello"))
        .env("PATH", &empty_path)
        .output()
        .expect("run astrixa run without Node.js on PATH");
    assert!(!run.status.success());
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("Node.js 16 or newer is required for `astrixa run`"),
        "{stderr}"
    );
    assert!(stderr.contains("https://nodejs.org/"), "{stderr}");
    assert_no_temporary_runners(&scratch.path().join("hello/build"));
}

#[cfg(unix)]
#[test]
fn run_rejects_node_before_version_16() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = ScratchDir::new();
    let cli = env!("CARGO_BIN_EXE_astrixa");
    let fake_bin = scratch.path().join("fake-bin");
    fs::create_dir(&fake_bin).expect("create fake binary directory");
    let node = fake_bin.join("node");
    fs::write(&node, "#!/bin/sh\nprintf 'v14.21.3\\n'\n").expect("write fake node");
    let mut permissions = fs::metadata(&node).expect("stat fake node").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&node, permissions).expect("make fake node executable");

    let create = Command::new(cli)
        .args(["new", "hello"])
        .current_dir(scratch.path())
        .output()
        .expect("run astrixa new");
    assert!(create.status.success());

    let run = Command::new(cli)
        .arg("run")
        .current_dir(scratch.path().join("hello"))
        .env("PATH", &fake_bin)
        .output()
        .expect("run astrixa run with old Node.js");
    assert!(!run.status.success());
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("Node.js 16 or newer is required"),
        "{stderr}"
    );
    assert!(stderr.contains("found v14.21.3"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn run_cleans_temporary_runner_after_node_failure() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = ScratchDir::new();
    let cli = env!("CARGO_BIN_EXE_astrixa");
    let fake_bin = scratch.path().join("fake-bin");
    fs::create_dir(&fake_bin).expect("create fake binary directory");
    let node = fake_bin.join("node");
    fs::write(
        &node,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then printf 'v20.0.0\\n'; exit 0; fi\nexit 17\n",
    )
    .expect("write fake node");
    let mut permissions = fs::metadata(&node).expect("stat fake node").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&node, permissions).expect("make fake node executable");

    let create = Command::new(cli)
        .args(["new", "hello"])
        .current_dir(scratch.path())
        .output()
        .expect("run astrixa new");
    assert!(create.status.success());

    let project = scratch.path().join("hello");
    let run = Command::new(cli)
        .arg("run")
        .current_dir(&project)
        .env("PATH", &fake_bin)
        .output()
        .expect("run astrixa run with failing Node.js");
    assert!(!run.status.success());
    assert_no_temporary_runners(&project.join("build"));
}
