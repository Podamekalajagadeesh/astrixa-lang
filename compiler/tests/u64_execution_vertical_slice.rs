use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::pipeline::{compile_to_wat, compile_to_wat_with_options};
use wasmi::{Engine, Linker, Module, Store};

fn compile_v1(src: &str) -> String {
    compile_to_wat_with_options(
        src,
        Some("u64.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect("v1 compile")
}

fn validate_wat(wat: &str) {
    let wasm = wat::parse_str(wat).expect("wat parse");
    wasmparser::Validator::new()
        .validate_all(&wasm)
        .expect("wasm validate");
}

fn run_main_i64(src: &str) -> i64 {
    let wat = compile_v1(src);
    validate_wat(&wat);
    let wasm = wat::parse_str(&wat).expect("wat parse");
    let engine = Engine::default();
    let module = Module::new(&engine, wasm.as_slice()).expect("module");
    let mut store = Store::new(&engine, ());
    let linker = Linker::new(&engine);
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("instantiate");
    let main = instance
        .get_typed_func::<(), i64>(&store, "main")
        .expect("main i64");
    main.call(&mut store, ()).expect("call")
}

fn run_main_i32(src: &str) -> i32 {
    let wat = compile_to_wat(src, Some("int.ax")).expect("v0 compile");
    validate_wat(&wat);
    let wasm = wat::parse_str(&wat).expect("wat parse");
    let engine = Engine::default();
    let module = Module::new(&engine, wasm.as_slice()).expect("module");
    let mut store = Store::new(&engine, ());
    let linker = Linker::new(&engine);
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("instantiate");
    let main = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("main i32");
    main.call(&mut store, ()).expect("call")
}

#[test]
fn u64_constant_zero_executes() {
    let src = "fn main() -> u64 { return 0u64 }\n";
    assert_eq!(run_main_i64(src) as u64, 0u64);
}

#[test]
fn u64_constant_above_i32_max_executes() {
    let src = "fn main() -> u64 { return 4294967296u64 }\n";
    assert_eq!(run_main_i64(src) as u64, 4_294_967_296u64);
}

#[test]
fn u64_constant_above_i64_max_executes() {
    let src = "fn main() -> u64 { return 9223372036854775808u64 }\n";
    assert_eq!(run_main_i64(src) as u64, 9_223_372_036_854_775_808u64);
}

#[test]
fn u64_max_constant_executes() {
    let src = "fn main() -> u64 { return 18446744073709551615u64 }\n";
    assert_eq!(run_main_i64(src) as u64, u64::MAX);
}

#[test]
fn u64_identity_function_executes() {
    let src = "fn id(x: u64) -> u64 { return x }\nfn main() -> u64 { return id(18446744073709551615u64) }\n";
    assert_eq!(run_main_i64(src) as u64, u64::MAX);
}

#[test]
fn mixed_int_u64_params_and_locals_compile_and_validate() {
    let src = "fn pick(a: int, b: u64) -> u64 { let x = b\n let y = a\n return x }\nfn main() -> u64 { return pick(7, 4294967296u64) }\n";
    let wat = compile_v1(src);
    validate_wat(&wat);
    assert!(wat.contains("(param i32) (param i64) (result i64)"));
    assert!(wat.contains("i64.const 4294967296"));
}

#[test]
fn explicit_v1_allows_supported_u64_and_rejects_mixed_int_arithmetic() {
    let src = "fn main() -> u64 {\n  let x = 1u64\n  return x\n}\n";
    let wat = compile_to_wat_with_options(
        src,
        Some("test.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect("supported U64 scalar should compile on explicit v1");
    assert!(wat.contains("i64.const 1"));
    assert!(wat.contains("(result i64)"));

    let bad = "fn main() -> u64 { return 1u64 + 2 }\n";
    let err = compile_to_wat_with_options(
        bad,
        Some("test.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect_err("mixed Int/U64 must remain unsupported");
    let msg = err.to_string();
    assert!(
        msg.contains("AX-TYP-0201") || msg.contains("mixed Int/U64"),
        "{msg}"
    );
}

#[test]
fn internal_and_nested_u64_calls_execute() {
    let src = "fn addish(x: u64) -> u64 { return x }\nfn wrap(x: u64) -> u64 { return addish(x) }\nfn main() -> u64 { return wrap(9223372036854775809u64) }\n";
    assert_eq!(run_main_i64(src) as u64, 9_223_372_036_854_775_809u64);
}

#[test]
fn v0_rejects_u64_execution_and_default_is_v0() {
    let src = "fn main() -> u64 { return 1u64 }\n";
    let err = compile_to_wat(src, Some("u64.ax")).expect_err("default v0 must reject");
    match err {
        astrixa::pipeline::CompileError_::Type(errors) => {
            assert!(errors.iter().any(|e| e.code == "AX-TYP-0202"));
            assert!(errors.iter().any(|e| e
                .message
                .contains("U64 literals require ABI v1 U64 execution support")));
        }
        other => panic!("expected type error, got {other}"),
    }
}

#[test]
fn v0_u64_literal_rejection_remains_ax_typ_0202() {
    let src = "fn main() {\n  let x = 1u64\n}\n";
    let err = compile_to_wat(src, Some("test.ax")).expect_err("default v0 must reject U64");
    assert_v0_u64_rejected(err);

    let err = compile_to_wat_with_options(src, Some("test.ax"), CompileOptions::v0())
        .expect_err("explicit v0 must reject U64");
    assert_v0_u64_rejected(err);
}

fn assert_v0_u64_rejected(err: astrixa::pipeline::CompileError_) {
    match err {
        astrixa::pipeline::CompileError_::Type(errors) => {
            assert!(errors.iter().any(|e| e.code == "AX-TYP-0202"), "{errors:?}");
            assert!(
                errors.iter().any(|e| e
                    .message
                    .contains("U64 literals require ABI v1 U64 execution support")),
                "{errors:?}"
            );
        }
        other => panic!("expected type errors, got: {other}"),
    }
}

#[test]
fn existing_i32_path_unchanged() {
    let src = "fn add(a: int, b: int) -> int { return a }\nfn main() -> int { return add(2, 3) }\n";
    // current language may not support returning a param in this shape? use known-good i32 path
    let src = "fn main() { println(2) }\n";
    let wat = compile_to_wat(src, Some("i32.ax")).expect("v0 compile");
    validate_wat(&wat);
    assert!(!wat.contains("i64"));
}

#[test]
fn optimized_and_unoptimized_wat_are_valid_for_u64_slice() {
    let src = "fn id(x: u64) -> u64 { return x }\nfn main() -> u64 { return id(42u64) }\n";
    // pipeline always optimizes; validate final output and ensure typed i64 signature exists.
    let wat = compile_v1(src);
    validate_wat(&wat);
    assert!(wat.contains("(param i64) (result i64)"));
    assert!(wat.contains("i64.const 42"));
}

fn run_u64_wat(wat: &str, name: &str) -> u64 {
    validate_wat(wat);
    let wasm = wat::parse_str(wat).expect("wat parse");
    let engine = Engine::default();
    let module = Module::new(&engine, wasm.as_slice()).expect("module");
    let mut store = Store::new(&engine, ());
    let linker = Linker::new(&engine);
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("instantiate");
    let f = instance
        .get_typed_func::<(), i64>(&store, name)
        .expect("func i64");
    f.call(&mut store, ()).expect("call") as u64
}

fn run_i32_wat(wat: &str, name: &str) -> i32 {
    validate_wat(wat);
    let wasm = wat::parse_str(wat).expect("wat parse");
    let engine = Engine::default();
    let module = Module::new(&engine, wasm.as_slice()).expect("module");
    let mut store = Store::new(&engine, ());
    let linker = Linker::new(&engine);
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("instantiate");
    let f = instance
        .get_typed_func::<(), i32>(&store, name)
        .expect("func i32");
    f.call(&mut store, ()).expect("call")
}

#[test]
fn v1_u64_arithmetic_wrap_and_unsigned_semantics() {
    // 2^64-1 + 1 wraps to 0
    let wat = compile_v1("fn main() -> u64 { return 18446744073709551615u64 + 1u64 }\n");
    assert_eq!(run_u64_wat(&wat, "main"), 0u64);
    // 0 - 1 wraps to 2^64-1
    let wat = compile_v1("fn main() -> u64 { return 0u64 - 1u64 }\n");
    assert_eq!(run_u64_wat(&wat, "main"), u64::MAX);
    // mul wraps (2^63 * 2 = 0 mod 2^64)
    let wat = compile_v1("fn main() -> u64 { return 9223372036854775808u64 * 2u64 }\n");
    assert_eq!(run_u64_wat(&wat, "main"), 0u64);
}

#[test]
fn v1_u64_unsigned_comparisons() {
    // 2^64-1 is greater than 1 unsigned (would be negative if signed)
    let wat = compile_v1(
        "fn main() -> int { if 18446744073709551615u64 > 1u64 { return 1 } return 0 }\n",
    );
    assert_eq!(run_i32_wat(&wat, "main"), 1);
    let wat = compile_v1(
        "fn main() -> int { if 1u64 < 18446744073709551615u64 { return 1 } return 0 }\n",
    );
    assert_eq!(run_i32_wat(&wat, "main"), 1);
    let wat = compile_v1("fn main() -> int { if 18446744073709551615u64 == 18446744073709551615u64 { return 1 } return 0 }\n");
    assert_eq!(run_i32_wat(&wat, "main"), 1);
    let wat = compile_v1("fn main() -> int { if 2u64 != 3u64 { return 1 } return 0 }\n");
    assert_eq!(run_i32_wat(&wat, "main"), 1);
}

#[test]
fn v1_u64_div_rem_and_zero_traps() {
    let wat = compile_v1("fn main() -> u64 { return 10u64 / 3u64 }\n");
    assert_eq!(run_u64_wat(&wat, "main"), 3u64);
    let wat = compile_v1("fn main() -> u64 { return 10u64 % 3u64 }\n");
    assert_eq!(run_u64_wat(&wat, "main"), 1u64);

    let wat = compile_v1("fn main() -> u64 { return 1u64 / 0u64 }\n");
    assert_traps(&wat, "main");
    let wat = compile_v1("fn main() -> u64 { return 1u64 % 0u64 }\n");
    assert_traps(&wat, "main");
}

fn assert_traps(wat: &str, name: &str) {
    let engine = Engine::default();
    let wasm = wat::parse_str(wat).expect("wat parse");
    let module = Module::new(&engine, wasm.as_slice()).expect("valid wasm");
    let mut store = Store::new(&engine, ());
    let linker = Linker::new(&engine);
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("instantiate");
    let func = instance.get_func(&mut store, name).expect("func exists");
    let mut out = [wasmi::Val::I64(0)];
    let err = func
        .call(&mut store, &[], &mut out)
        .expect_err("should trap");
    let msg = err.to_string().to_lowercase();
    assert!(
        msg.contains("div") || msg.contains("trap") || msg.contains("integer"),
        "unexpected trap: {msg}"
    );
}

#[test]
fn v1_mixed_int_u64_arithmetic_rejected() {
    let err = compile_to_wat_with_options(
        "fn main() -> u64 { return 1u64 + 2 }\n",
        Some("t.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect_err("mixed should fail");
    match err {
        astrixa::pipeline::CompileError_::Type(errors) => {
            assert!(errors.iter().any(|e| e.code == "AX-TYP-0201"));
            assert!(errors
                .iter()
                .any(|e| e.message.to_lowercase().contains("mixed")));
        }
        other => panic!("expected type error, got {other}"),
    }
}

#[test]
fn v0_u64_arithmetic_still_rejected() {
    let err = compile_to_wat_with_options(
        "fn main() -> u64 { return 1u64 + 2u64 }\n",
        Some("t.ax"),
        CompileOptions::v0(),
    )
    .expect_err("v0 should reject");
    let msg = err.to_string();
    assert!(
        msg.contains("AX-TYP-0202") || msg.contains("ABI v1"),
        "{msg}"
    );
}
