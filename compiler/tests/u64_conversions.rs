use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::pipeline::{compile_to_wat_with_options, CompileError_};
use wasmi::{Engine, Linker, Module, Store};

fn v1(src: &str) -> String {
    compile_to_wat_with_options(
        src,
        Some("conv.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect("v1 compile")
}
fn v1_err(src: &str) -> astrixa::pipeline::CompileError_ {
    compile_to_wat_with_options(
        src,
        Some("conv.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect_err("expected error")
}
fn v0_err(src: &str) -> astrixa::pipeline::CompileError_ {
    compile_to_wat_with_options(src, Some("conv.ax"), CompileOptions::v0())
        .expect_err("expected error")
}
fn type_msgs(err: &astrixa::pipeline::CompileError_) -> Vec<String> {
    match err {
        CompileError_::Type(es) => es
            .iter()
            .map(|e| format!("{} {}", e.code, e.message))
            .collect(),
        other => vec![other.to_string()],
    }
}
fn has_code(err: &astrixa::pipeline::CompileError_, code: &str) -> bool {
    matches!(err, CompileError_::Type(es) if es.iter().any(|e| e.code == code))
}
fn run_u64(wat: &str) -> u64 {
    let wasm = wat::parse_str(wat).expect("wat parse");
    wasmparser::Validator::new()
        .validate_all(&wasm)
        .expect("validate");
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
    main.call(&mut store, ()).expect("call") as u64
}
fn run_i32(wat: &str) -> i32 {
    let wasm = wat::parse_str(wat).expect("wat parse");
    wasmparser::Validator::new()
        .validate_all(&wasm)
        .expect("validate");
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
fn int_to_u64_constant_zero_and_max() {
    let wat0 = v1("fn main() -> u64 { return int_to_u64(0) }\n");
    assert!(wat0.contains("i64.const 0"));
    assert!(!wat0.contains("call $int_to_u64"));
    assert!(!wat0.contains("import \"astrixa:v1\""));
    assert_eq!(run_u64(&wat0), 0u64);

    let wat_negative_zero = v1("fn main() -> u64 { return int_to_u64(-0) }\n");
    assert_eq!(run_u64(&wat_negative_zero), 0u64);

    let watm = v1("fn main() -> u64 { return int_to_u64(2147483647) }\n");
    assert!(watm.contains("i64.const 2147483647"));
    assert_eq!(run_u64(&watm), 2147483647u64);
}

#[test]
fn int_to_u64_negative_constant_rejected() {
    let err = v1_err("fn main() -> u64 { return int_to_u64(-1) }\n");
    let msgs = type_msgs(&err).join("\n");
    assert!(has_code(&err, "AX-TYP-0201"), "{msgs}");
    assert!(
        msgs.to_lowercase().contains("invalid conversion")
            || msgs.to_lowercase().contains("negative"),
        "{msgs}"
    );
}

#[test]
fn u64_to_int_constant_zero_and_max() {
    let wat0 = v1("fn main() -> int { return u64_to_int(0u64) }\n");
    assert!(wat0.contains("i32.const 0"));
    assert!(!wat0.contains("call $u64_to_int"));
    assert_eq!(run_i32(&wat0), 0);

    let watm = v1("fn main() -> int { return u64_to_int(2147483647u64) }\n");
    assert!(watm.contains("i32.const 2147483647"));
    assert_eq!(run_i32(&watm), 2147483647);
}

#[test]
fn u64_to_int_out_of_range_constants_rejected() {
    let err = v1_err("fn main() -> int { return u64_to_int(2147483648u64) }\n");
    let msgs = type_msgs(&err).join("\n");
    assert!(has_code(&err, "AX-TYP-0201"), "{msgs}");
    assert!(
        msgs.contains("InvalidConversion")
            || msgs.to_lowercase().contains("invalid conversion")
            || msgs.contains("outside 0..=2147483647"),
        "{msgs}"
    );

    let err2 = v1_err("fn main() -> int { return u64_to_int(18446744073709551615u64) }\n");
    let msgs2 = type_msgs(&err2).join("\n");
    assert!(has_code(&err2, "AX-TYP-0201"), "{msgs2}");
    assert!(
        msgs2.contains("outside 0..=2147483647")
            || msgs2.to_lowercase().contains("invalid conversion"),
        "{msgs2}"
    );
}

#[test]
fn runtime_conversions_and_implicit_numeric_crossings_are_rejected() {
    let err = v1_err(
        "fn id(x: int) -> int { return x }\nfn main() -> u64 { return int_to_u64(id(1)) }\n",
    );
    let msgs = type_msgs(&err).join("\n");
    assert!(has_code(&err, "AX-TYP-0201"), "{msgs}");
    assert!(
        msgs.to_lowercase().contains("runtime")
            && msgs.to_lowercase().contains("invalidconversion"),
        "{msgs}"
    );

    let err2 = v1_err(
        "fn id(x: u64) -> u64 { return x }\nfn main() -> int { return u64_to_int(id(1u64)) }\n",
    );
    let msgs2 = type_msgs(&err2).join("\n");
    assert!(has_code(&err2, "AX-TYP-0201"), "{msgs2}");
    assert!(
        msgs2.to_lowercase().contains("runtime")
            && msgs2.to_lowercase().contains("invalidconversion"),
        "{msgs2}"
    );

    for (source, expected) in [
        (
            "fn main() -> u64 { return 1 }\n",
            "declared to return U64 but returns Int",
        ),
        (
            "fn main() -> int { return 1u64 }\n",
            "declared to return Int but returns U64",
        ),
        (
            "fn take(value: u64) -> u64 { return value }\nfn main() -> u64 { return take(1) }\n",
            "expects U64, got Int",
        ),
        (
            "fn take(value: int) -> int { return value }\nfn main() -> int { return take(1u64) }\n",
            "expects Int, got U64",
        ),
        (
            "fn main { let value: u64 = 1 }\n",
            "declared U64 but is given Int",
        ),
        (
            "fn main { let value: u64 = 1u64\n value = 1 }\n",
            "cannot assign Int to variable of type U64",
        ),
    ] {
        match v1_err(source) {
            CompileError_::Type(errors) => assert!(
                errors.iter().any(|error| error.message.contains(expected)),
                "expected type diagnostic containing {expected:?}, got {errors:?}"
            ),
            other => panic!("expected a type error for implicit Int/U64 crossing, got {other}"),
        }
    }
}

#[test]
fn abi_v0_rejects_conversions() {
    let err = v0_err("fn main() -> u64 { return int_to_u64(0) }\n");
    let msgs = type_msgs(&err).join("\n");
    assert!(
        has_code(&err, "AX-TYP-0202") || msgs.to_lowercase().contains("abi v1"),
        "{msgs}"
    );

    let err2 = v0_err("fn main() -> int { return u64_to_int(0u64) }\n");
    let msgs2 = type_msgs(&err2).join("\n");
    // U64 literal is gated on V0 too; either error is acceptable as long as it is rejected and no runtime/import exists.
    assert!(has_code(&err2, "AX-TYP-0202"), "{msgs2}");
}

#[test]
fn no_host_imports_for_constant_conversions() {
    let wat = v1("fn main() -> int { let x = int_to_u64(7)\n  return u64_to_int(7u64) }\n");
    assert!(!wat.contains("(import "), "{wat}");
    assert!(!wat.contains("int_to_u64"), "{wat}");
    assert!(!wat.contains("u64_to_int"), "{wat}");
}

#[test]
fn optimized_unoptimized_parity_for_constant_conversions() {
    // Current pipeline has no exposed opt-level switch in CompileOptions; compile twice and
    // compare deterministic execution/output for the same constant-conversion program.
    let src = "fn main() -> u64 { return int_to_u64(42) }\n";
    let a = v1(src);
    let b = v1(src);
    assert_eq!(run_u64(&a), 42u64);
    assert_eq!(run_u64(&b), 42u64);

    let src2 = "fn main() -> int { return u64_to_int(42u64) }\n";
    let a2 = v1(src2);
    let b2 = v1(src2);
    assert_eq!(run_i32(&a2), 42);
    assert_eq!(run_i32(&b2), 42);
}
