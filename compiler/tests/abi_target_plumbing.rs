use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::pipeline::{compile_to_wat, compile_to_wat_with_options};
use wasmparser::Validator;

fn validate_wat(wat: &str) {
    let bytes = wat::parse_str(wat).expect("WAT should parse");
    Validator::new()
        .validate_all(&bytes)
        .expect("WASM should validate");
}

#[test]
fn defaults_to_v0_for_existing_entrypoints() {
    assert_eq!(AbiTarget::default(), AbiTarget::V0);
    assert_eq!(CompileOptions::default().abi_target, AbiTarget::V0);
    assert_eq!(CompileOptions::v0().abi_target, AbiTarget::V0);
}

#[test]
fn explicit_v0_selection_preserves_current_behavior() {
    let src = "fn main() {\n  let x = 1\n  println(x)\n}\n";
    let wat_default = compile_to_wat(src, Some("test.ax")).expect("default compile");
    let wat_v0 = compile_to_wat_with_options(src, Some("test.ax"), CompileOptions::v0())
        .expect("explicit v0 compile");
    assert_eq!(wat_default, wat_v0);
    validate_wat(&wat_v0);
    assert!(!wat_v0.contains("i64"));
    assert!(!wat_v0.contains("astrixa.abi"));
    assert!(!wat_v0.contains("astrixa:v1"));
}

#[test]
fn explicit_v1_selection_is_represented_but_no_v1_marker_or_i64_for_v0_program() {
    let src = "fn main() {\n  println(1)\n}\n";
    let wat_v1 = compile_to_wat_with_options(
        src,
        Some("test.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect("v1 target should compile existing v0-safe program");
    validate_wat(&wat_v1);
    // ABI markers are attached to binary output; WAT remains unmarked.
    assert!(!wat_v1.contains("astrixa.abi"));
    assert!(!wat_v1.contains("astrixa:v1"));
    assert!(!wat_v1.contains("i64"));
}

#[test]
fn v0_import_surface_has_no_abi_v1_namespace() {
    let src = "fn main() {\n  println(\"hi\")\n}\n";
    let wat =
        compile_to_wat_with_options(src, Some("test.ax"), CompileOptions::v0()).expect("compile");
    assert!(wat.contains("(import \"env\" \"println_text\""));
    assert!(!wat.contains("astrixa:v1"));
    assert!(!wat.contains("(import \"astrixa:v1\""));
}
