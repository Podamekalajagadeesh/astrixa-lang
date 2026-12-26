use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use wasmparser::{Parser, Payload};

fn tmp_dir(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    p.push(format!("astrixa_{name}_{}_{}", std::process::id(), nanos));
    fs::create_dir_all(&p).unwrap();
    p
}

fn custom_sections(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for payload in Parser::new(0).parse_all(bytes) {
        if let Payload::CustomSection(r) = payload.expect("parse") {
            out.push((r.name().to_string(), r.data().to_vec()));
        }
    }
    out
}

fn run_compile_wasm(args: &[&str]) -> std::process::Output {
    let exe = env!("CARGO_BIN_EXE_compile_wasm");
    Command::new(exe)
        .args(args)
        .output()
        .expect("run compile_wasm")
}

#[test]
fn compile_wasm_default_wat_output() {
    let dir = tmp_dir("cw_default");
    let src = dir.join("main.ax");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();
    let output = run_compile_wasm(&[src.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "default wat compile failed: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let out = dir.join("main.wat");
    let wat = fs::read_to_string(&out).expect("wat output exists");
    assert!(wat.contains("(module"));
    assert!(!out.with_extension("wasm").exists());
}

#[test]
fn compile_wasm_v0_wasm_has_no_abi_v1_marker() {
    let dir = tmp_dir("cw_v0");
    let src = dir.join("main.ax");
    let out = dir.join("main_v0.wasm");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();

    let output = run_compile_wasm(&[
        src.to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
        "--abi",
        "v0",
        "--emit-wasm",
    ]);
    assert!(
        output.status.success(),
        "compile_wasm v0 failed: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let bytes = fs::read(&out).unwrap();
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("valid wasm");
    let markers: Vec<_> = custom_sections(&bytes)
        .into_iter()
        .filter(|(n, _)| n == "astrixa.abi")
        .collect();
    assert!(
        markers.is_empty(),
        "ABI v0 must not emit astrixa.abi marker"
    );
}

#[test]
fn compile_wasm_v1_wasm_has_exactly_one_valid_marker() {
    let dir = tmp_dir("cw_v1");
    let src = dir.join("main.ax");
    let out = dir.join("main_v1.wasm");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();

    let output = run_compile_wasm(&[
        src.to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
        "--abi",
        "v1",
        "--emit-wasm",
    ]);
    assert!(
        output.status.success(),
        "compile_wasm v1 failed: stdout=\n{}\nstderr=\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let bytes = fs::read(&out).unwrap();
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("valid wasm");
    let markers: Vec<_> = custom_sections(&bytes)
        .into_iter()
        .filter(|(n, _)| n == "astrixa.abi")
        .collect();
    assert_eq!(markers.len(), 1, "expected exactly one astrixa.abi marker");
    assert_eq!(
        markers[0].1,
        vec![
            0x41, 0x58, 0x41, 0x42, 0x31, 0x01, 0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x01, 0x00,
            0x06, 0x00
        ],
        "marker payload must match approved u64_i64_slice_v1_minimal profile"
    );

    for payload in Parser::new(0).parse_all(&bytes) {
        if let Payload::ImportSection(r) = payload.expect("parse") {
            for group in r {
                let group = group.expect("import group");
                for imp in group {
                    let (_offset, imp) = imp.expect("import");
                    assert_ne!(imp.module, "astrixa:v1");
                }
            }
        }
    }
}

#[test]
fn compile_wasm_rejects_missing_abi_value() {
    let dir = tmp_dir("cw_badabi_missing");
    let src = dir.join("main.ax");
    let out = dir.join("out.wasm");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();
    let output = run_compile_wasm(&[
        src.to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
        "--abi",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Missing value for --abi"),
        "stderr: {stderr}"
    );
    assert!(
        !out.exists(),
        "output artifact must not be written on arg error"
    );
}

#[test]
fn compile_wasm_rejects_abi_followed_by_flag() {
    let dir = tmp_dir("cw_badabi_flag");
    let src = dir.join("main.ax");
    let out = dir.join("out.wasm");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();
    let output = run_compile_wasm(&[
        src.to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
        "--abi",
        "--emit-wasm",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Missing value for --abi"),
        "stderr: {stderr}"
    );
    assert!(
        !out.exists(),
        "output artifact must not be written on arg error"
    );
}

#[test]
fn compile_wasm_rejects_invalid_abi_value() {
    let dir = tmp_dir("cw_badabi_value");
    let src = dir.join("main.ax");
    let out = dir.join("out.wasm");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();
    let output = run_compile_wasm(&[
        src.to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
        "--abi",
        "v2",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Unknown ABI target 'v2'"),
        "stderr: {stderr}"
    );
    assert!(
        !out.exists(),
        "output artifact must not be written on arg error"
    );
}

#[test]
fn compile_wasm_rejects_unknown_flag() {
    let dir = tmp_dir("cw_unknown_flag");
    let src = dir.join("main.ax");
    let out = dir.join("out.wasm");
    fs::write(&src, "fn main() { println(1) }\n").unwrap();
    let output = run_compile_wasm(&[src.to_str().unwrap(), "--wat-nope"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Unknown argument '--wat-nope'"),
        "stderr: {stderr}"
    );
    assert!(!out.exists());
}
