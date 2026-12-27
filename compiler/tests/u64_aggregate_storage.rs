use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::pipeline::{compile_to_wasm_bytes_with_options, compile_to_wat_with_options};

fn assert_v1_u64_storage_rejected(src: &str, contexts: &[&str]) {
    let err = compile_to_wasm_bytes_with_options(
        src,
        Some("u64_aggregate.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect_err("U64 aggregate storage must be rejected during typechecking");

    match err {
        astrixa::pipeline::CompileError_::Type(errors) => {
            for context in contexts {
                assert!(
                    errors.iter().any(|error| {
                        error.code == "AX-TYP-0203" && error.message.contains(context)
                    }),
                    "missing AX-TYP-0203 diagnostic for {context}: {errors:?}"
                );
            }
        }
        other => panic!("expected type errors, got {other}"),
    }
}

#[test]
fn v1_rejects_u64_record_fields_in_nested_function_aggregates() {
    assert_v1_u64_storage_rejected(
        r#"
struct Inner { value: u64 }
struct Outer { inner: Inner }
fn identity(value: Outer) -> Outer { return value }
fn main {
  let inner = Inner { value: 1u64 }
  let outer = Outer { inner: inner }
  let copy = identity(outer)
}
"#,
        &["record field 'Inner.value'"],
    );
}

#[test]
fn v1_rejects_u64_array_elements_before_lowering() {
    let err = compile_to_wat_with_options(
        "fn main { let values = [1u64] }\n",
        Some("u64_array.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect_err("U64 array elements have no supported storage layout");

    match err {
        astrixa::pipeline::CompileError_::Type(errors) => {
            assert!(errors.iter().any(|error| error.message
                == "array elements must be integers, text, records, or nested arrays, found U64"))
        }
        other => panic!("expected type errors, got {other}"),
    }
}

#[test]
fn v1_rejects_u64_values_at_i32_map_storage_boundaries() {
    assert_v1_u64_storage_rejected(
        r#"
fn write(m: map, key: int, value: u64) {
  m[key] = value
  storage_get(value)
  storage_set(value, value)
  storage_map_set(1, 2, value)
}
fn main { }
"#,
        &[
            "map index assignment value",
            "'storage_get' argument 0",
            "'storage_set' argument 0",
            "'storage_set' argument 1",
            "'storage_map_set' argument 2",
        ],
    );
}
