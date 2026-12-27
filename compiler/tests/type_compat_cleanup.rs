use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::pipeline::{compile_to_wat, compile_to_wat_with_options, CompileError_};

fn errs(src: &str) -> Vec<astrixa::error::CompileError> {
    match compile_to_wat(src, Some("t.ax")).unwrap_err() {
        CompileError_::Type(e) => e,
        CompileError_::Parse(e) => panic!("parse error: {e}"),
        CompileError_::Lowering(e) => panic!("lowering error: {e}"),
        CompileError_::Codegen(e) => panic!("codegen error: {e}"),
    }
}
fn ok(src: &str) {
    compile_to_wat(src, Some("t.ax")).unwrap_or_else(|e| panic!("unexpected error: {e}"));
}

#[test]
fn rejects_string_to_bytes32_assignment() {
    let e = errs("fn main() {\n  let s = \"hello\"\n  let b: bytes32 = s\n  println(1)\n}\n");
    assert!(
        e.iter()
            .any(|d| d.message.contains("declared Bytes32") && d.message.contains("given String")),
        "{e:?}"
    );
}

#[test]
fn rejects_bytes32_to_string_assignment() {
    let e = errs("fn main() {\n  let b: bytes32 = 0\n  let s: string = b\n  println(s)\n}\n");
    assert!(
        e.iter()
            .any(|d| d.message.contains("declared String") && d.message.contains("given Bytes32")),
        "{e:?}"
    );
}

#[test]
fn rejects_string_bytes32_equality() {
    let e = errs(
        "fn main() {\n  let b: bytes32 = 0\n  let s = \"hi\"\n  if b == s { println(1) }\n}\n",
    );
    assert!(
        e.iter().any(|d| d.message.contains(
            "requires compatible Int, Bool, Address, Bytes32, U64, U256, or text operands"
        )),
        "{e:?}"
    );
}

#[test]
fn u64_arithmetic_is_rejected_explicitly() {
    let e =
        errs("fn main() {\n  let a: u64 = 1\n  let b: u64 = 2\n  let c = a + b\n  println(1)\n}\n");
    let d = e
        .iter()
        .find(|d| d.message.contains("U64 arithmetic is not supported yet"))
        .unwrap_or_else(|| panic!("{e:?}"));
    assert_eq!(d.code, "AX-TYP-0201");
}

#[test]
fn u64_u64_comparison_respects_abi_target_gate() {
    let src = "fn main(a: u64, b: u64) {\n  if a < b { println(1) }\n}\n";
    let v0_errors = errs(src);
    assert!(
        v0_errors.iter().any(|d| {
            d.code == "AX-TYP-0202"
                && d.message
                    .contains("U64 comparisons require ABI v1 U64 execution support")
        }),
        "{v0_errors:?}"
    );

    compile_to_wat_with_options(
        src,
        Some("t.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .unwrap_or_else(|e| panic!("ABI v1 U64 comparison should compile: {e}"));
}

#[test]
fn existing_int_address_u256_examples_still_compile() {
    ok("contract C {\n  state owner: Address\n  state value: u256\n  fn init() { owner = msg.sender\n value = 0 }\n  fn inc() { value = value + 1 }\n}\n");
}

#[test]
fn mixed_u64_u256_arithmetic_is_rejected_all_ops_and_orders() {
    // U64 op U256
    for (op, expr) in [
        ("+", "a + c"),
        ("-", "a - c"),
        ("*", "a * c"),
        ("/", "a / c"),
        ("%", "a % c"),
    ] {
        let src = format!(
            "fn main() {{\n  let a: u64 = 1\n  let c: u256 = 2\n  let r = {}\n  println(1)\n}}\n",
            expr
        );
        let e = errs(&src);
        assert!(
            e.iter().any(|d| d
                .message
                .contains("mixed U64/U256 arithmetic is not supported")),
            "expected mixed U64/U256 rejection for U64 {} U256, got: {e:?}",
            op
        );
        assert!(
            e.iter().any(|d| d.code == "AX-TYP-0201"),
            "expected AX-TYP-0201 for U64 {} U256, got: {e:?}",
            op
        );
    }
    // U256 op U64
    for (op, expr) in [
        ("+", "c + a"),
        ("-", "c - a"),
        ("*", "c * a"),
        ("/", "c / a"),
        ("%", "c % a"),
    ] {
        let src = format!(
            "fn main() {{\n  let a: u64 = 1\n  let c: u256 = 2\n  let r = {}\n  println(1)\n}}\n",
            expr
        );
        let e = errs(&src);
        assert!(
            e.iter().any(|d| d
                .message
                .contains("mixed U64/U256 arithmetic is not supported")),
            "expected mixed U64/U256 rejection for U256 {} U64, got: {e:?}",
            op
        );
        assert!(
            e.iter().any(|d| d.code == "AX-TYP-0201"),
            "expected AX-TYP-0201 for U256 {} U64, got: {e:?}",
            op
        );
    }
}

#[test]
fn int_u256_arithmetic_still_compatible() {
    ok("fn main() {\n  let a: u256 = 2\n  let b = a + 1\n  let c = 1 + a\n  let d = a - 1\n  let e = a * 2\n  println(1)\n}\n");
}

#[test]
fn u256_u256_arithmetic_still_works() {
    ok("fn main() {\n  let a: u256 = 2\n  let b: u256 = 3\n  let c = a + b\n  let d = a - b\n  let e = a * b\n  let f = a / b\n  let g = a % b\n  println(1)\n}\n");
}

#[test]
fn u64_int_and_u64_u64_restrictions_unchanged() {
    // Mixed U64/Int arithmetic has a dedicated rejection diagnostic.
    let e = errs("fn main() {\n  let a: u64 = 1\n  let c = a + 1\n  println(1)\n}\n");
    assert!(
        e.iter().any(|d| d.code == "AX-TYP-0201"
            && d.message
                .contains("mixed Int/U64 arithmetic is not supported")),
        "{e:?}"
    );
    // u64 + u64 rejected by existing U64 path
    let e2 =
        errs("fn main() {\n  let a: u64 = 1\n  let b: u64 = 2\n  let c = a + b\n  println(1)\n}\n");
    assert!(
        e2.iter()
            .any(|d| d.message.contains("U64 arithmetic is not supported yet")),
        "{e2:?}"
    );
}

#[test]
fn int_cannot_initialize_map_variable() {
    let e = errs("fn main() {\n  let m: map = 1\n  println(1)\n}\n");
    assert!(
        e.iter()
            .any(|d| d.message.contains("declared Map") && d.message.contains("given Int")),
        "{e:?}"
    );
}

#[test]
fn map_cannot_initialize_int_variable() {
    let e = errs(
        "contract C {\n  state m: map\n  fn f() {\n    let x: int = m\n    println(1)\n  }\n}\n",
    );
    assert!(
        e.iter()
            .any(|d| d.message.contains("declared Int") && d.message.contains("given Map")),
        "{e:?}"
    );
}

#[test]
fn int_cannot_be_passed_to_map_parameter() {
    let e = errs("fn take(m: map) { }\nfn main() {\n  take(1)\n}\n");
    assert!(
        e.iter()
            .any(|d| d.message.contains("expects Map") && d.message.contains("got Int")),
        "{e:?}"
    );
}

#[test]
fn map_cannot_be_passed_to_int_parameter() {
    let e = errs(
        "fn take(x: int) { println(x) }\ncontract C {\n  state m: map\n  fn f() { take(m) }\n}\n",
    );
    assert!(
        e.iter()
            .any(|d| d.message.contains("expects Int") && d.message.contains("got Map")),
        "{e:?}"
    );
}

#[test]
fn int_cannot_be_returned_as_map() {
    let e = errs("fn f() -> map {\n  return 1\n}\nfn main() { println(1) }\n");
    assert!(
        e.iter()
            .any(|d| d.message.contains("declared to return Map")
                && d.message.contains("returns Int")),
        "{e:?}"
    );
}

#[test]
fn map_cannot_be_returned_as_int() {
    let e = errs("contract C {\n  state m: map\n  fn f() -> int {\n    return m\n  }\n}\n");
    assert!(
        e.iter()
            .any(|d| d.message.contains("declared to return Int")
                && d.message.contains("returns Map")),
        "{e:?}"
    );
}

#[test]
fn existing_map_declarations_and_indexing_still_work() {
    ok(r#"
contract Ledger {
  state balances: map
  fn set(addr: Address, amount: u256) {
    balances[addr] = amount
  }
  fn get(addr: Address) -> int {
    return balances[addr]
  }
}
"#);
}

#[test]
fn existing_astrixcoin_map_storage_behavior_unchanged() {
    // From roadmap: map + storage hooks compile
    ok(r#"
contract Token {
  state balances: map
  state owner: Address
  event Transfer(to: Address, amount: u256)
  fn mint(to: Address, amount: u256) {
    balances[to] = amount
    emit(Transfer { to: to, amount: amount })
  }
}
"#);
}

#[test]
fn direct_storage_map_set_rejects_string_value() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f() { storage_map_set(1, 2, "hi") }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map value")
            && d.message.contains("String")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_rejects_bytes_value() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f(b: bytes) { storage_map_set(1, 2, b) }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map value")
            && d.message.contains("Bytes")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_accepts_int_u256_address_bool_values() {
    ok(r#"
contract C {
  state m: map
  fn f(a: Address, v: u256, b: bool) {
    storage_map_set(1, 2, 3)
    storage_map_set(1, 2, v)
    storage_map_set(1, a, a)
    storage_map_set(1, 2, b)
  }
}
"#);
}

#[test]
fn map_index_assignment_still_rejects_string_bytes_like_before() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f() { m[1] = "hi" }
}
"#,
    );
    assert!(
        e.iter()
            .any(|d| d.message.contains("map value must be") && d.message.contains("String")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_rejects_string_value_via_expr_call_path() {
    // Direct call path (ExprKind::Call) - explicit extra coverage.
    let e = errs(
        r#"
contract C {
  fn f() { storage_map_set(0, 1, "x") }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map value")
            && d.message.contains("String")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_rejects_bytes_value_via_expr_call_path() {
    let e = errs(
        r#"
contract C {
  fn f(b: bytes) { storage_map_set(0, 1, b) }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map value")
            && d.message.contains("Bytes")),
        "{e:?}"
    );
}

#[test]
fn map_index_read_rejects_string_key() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f() -> int { return m["k"] }
}
"#,
    );
    assert!(
        e.iter().any(
            |d| d.message.contains("map key type String is not supported")
                && d.message.contains("i32 storage-key")
        ),
        "{e:?}"
    );
}

#[test]
fn map_index_read_rejects_bytes_key() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f(b: bytes) -> int { return m[b] }
}
"#,
    );
    assert!(
        e.iter().any(
            |d| d.message.contains("map key type Bytes is not supported")
                && d.message.contains("i32 storage-key")
        ),
        "{e:?}"
    );
}

#[test]
fn map_index_assign_rejects_string_key() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f() { m["k"] = 1 }
}
"#,
    );
    assert!(
        e.iter().any(
            |d| d.message.contains("map key type String is not supported")
                && d.message.contains("i32 storage-key")
        ),
        "{e:?}"
    );
}

#[test]
fn map_index_assign_rejects_bytes_key() {
    let e = errs(
        r#"
contract C {
  state m: map
  fn f(b: bytes) { m[b] = 1 }
}
"#,
    );
    assert!(
        e.iter().any(
            |d| d.message.contains("map key type Bytes is not supported")
                && d.message.contains("i32 storage-key")
        ),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_get_rejects_string_key() {
    let e = errs(
        r#"
contract C {
  fn f() -> int { return storage_map_get(1, "k") }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_get")
            && d.message.contains("map key type String is not supported")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_get_rejects_bytes_key() {
    let e = errs(
        r#"
contract C {
  fn f(b: bytes) -> int { return storage_map_get(1, b) }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_get")
            && d.message.contains("map key type Bytes is not supported")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_rejects_string_key() {
    let e = errs(
        r#"
contract C {
  fn f() { storage_map_set(1, "k", 2) }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map key type String is not supported")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_rejects_bytes_key() {
    let e = errs(
        r#"
contract C {
  fn f(b: bytes) { storage_map_set(1, b, 2) }
}
"#,
    );
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map key type Bytes is not supported")),
        "{e:?}"
    );
}

#[test]
fn int_and_address_and_bool_map_keys_still_work() {
    ok(r#"
contract C {
  state m: map
  fn f(a: Address, b: bool) {
    m[1] = 1
    m[a] = 2
    m[b] = 3
    let x = m[1]
    let y = m[a]
    let z = m[b]
  }
}
"#);
}

#[test]
fn map_index_read_rejects_u64_key() {
    let e = errs(r#"contract C { state m: map fn f(k: u64) -> int { return m[k] } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map key type U64 is not supported")
                && d.message.contains("i32 storage-key ABI")),
        "{e:?}"
    );
}
#[test]
fn map_index_read_rejects_u256_key() {
    let e = errs(r#"contract C { state m: map fn f(k: u256) -> int { return m[k] } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map key type U256 is not supported")
                && d.message.contains("i32 storage-key ABI")),
        "{e:?}"
    );
}
#[test]
fn map_index_read_rejects_bytes32_key() {
    let e = errs(r#"contract C { state m: map fn f(k: bytes32) -> int { return m[k] } }"#);
    assert!(
        e.iter().any(
            |d| d.message.contains("map key type Bytes32 is not supported")
                && d.message.contains("i32 storage-key ABI")
        ),
        "{e:?}"
    );
}

#[test]
fn map_index_assign_rejects_u64_key() {
    let e = errs(r#"contract C { state m: map fn f(k: u64) { m[k] = 1 } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map key type U64 is not supported")
                && d.message.contains("i32 storage-key ABI")),
        "{e:?}"
    );
}
#[test]
fn map_index_assign_rejects_u256_key() {
    let e = errs(r#"contract C { state m: map fn f(k: u256) { m[k] = 1 } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map key type U256 is not supported")
                && d.message.contains("i32 storage-key ABI")),
        "{e:?}"
    );
}
#[test]
fn map_index_assign_rejects_bytes32_key() {
    let e = errs(r#"contract C { state m: map fn f(k: bytes32) { m[k] = 1 } }"#);
    assert!(
        e.iter().any(
            |d| d.message.contains("map key type Bytes32 is not supported")
                && d.message.contains("i32 storage-key ABI")
        ),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_get_rejects_u64_key() {
    let e = errs(r#"contract C { fn f(k: u64) -> int { return storage_map_get(1, k) } }"#);
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_get")
            && d.message.contains("map key type U64 is not supported")),
        "{e:?}"
    );
}
#[test]
fn direct_storage_map_get_rejects_u256_key() {
    let e = errs(r#"contract C { fn f(k: u256) -> int { return storage_map_get(1, k) } }"#);
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_get")
            && d.message.contains("map key type U256 is not supported")),
        "{e:?}"
    );
}
#[test]
fn direct_storage_map_get_rejects_bytes32_key() {
    let e = errs(r#"contract C { fn f(k: bytes32) -> int { return storage_map_get(1, k) } }"#);
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_get")
            && d.message.contains("map key type Bytes32 is not supported")),
        "{e:?}"
    );
}

#[test]
fn direct_storage_map_set_rejects_u64_key() {
    let e = errs(r#"contract C { fn f(k: u64) { storage_map_set(1, k, 2) } }"#);
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map key type U64 is not supported")),
        "{e:?}"
    );
}
#[test]
fn direct_storage_map_set_rejects_u256_key() {
    let e = errs(r#"contract C { fn f(k: u256) { storage_map_set(1, k, 2) } }"#);
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map key type U256 is not supported")),
        "{e:?}"
    );
}
#[test]
fn direct_storage_map_set_rejects_bytes32_key() {
    let e = errs(r#"contract C { fn f(k: bytes32) { storage_map_set(1, k, 2) } }"#);
    assert!(
        e.iter().any(|d| d.message.contains("storage_map_set")
            && d.message.contains("map key type Bytes32 is not supported")),
        "{e:?}"
    );
}

#[test]
fn u256_map_value_still_supported_for_address_keyed_maps() {
    ok(r#"
contract C {
  state m: map
  fn f(a: Address, v: u256) {
    m[a] = v
    let x = m[a]
  }
}
"#);
}

#[test]
fn map_id_accepts_int_bool_address_for_storage_map_builtins() {
    ok(r#"
contract C {
  fn f(a: Address, b: bool) {
    storage_map_set(1, 2, 3)
    storage_map_set(a, 2, 3)
    storage_map_set(b, 2, 3)
    let x = storage_map_get(1, 2)
    let y = storage_map_get(a, 2)
    let z = storage_map_get(b, 2)
  }
}
"#);
}

#[test]
fn storage_map_get_rejects_u64_map_id() {
    let e = errs(r#"contract C { fn f(id: u64) -> int { return storage_map_get(id, 1) } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map id type U64 is not supported")
                && d.message.contains("argument 0")),
        "{e:?}"
    );
}
#[test]
fn storage_map_get_rejects_u256_map_id() {
    let e = errs(r#"contract C { fn f(id: u256) -> int { return storage_map_get(id, 1) } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map id type U256 is not supported")
                && d.message.contains("argument 0")),
        "{e:?}"
    );
}
#[test]
fn storage_map_get_rejects_bytes32_map_id() {
    let e = errs(r#"contract C { fn f(id: bytes32) -> int { return storage_map_get(id, 1) } }"#);
    assert!(
        e.iter().any(
            |d| d.message.contains("map id type Bytes32 is not supported")
                && d.message.contains("argument 0")
        ),
        "{e:?}"
    );
}
#[test]
fn storage_map_get_rejects_string_map_id() {
    let e = errs(r#"contract C { fn f() -> int { return storage_map_get("m", 1) } }"#);
    assert!(
        e.iter().any(
            |d| d.message.contains("map id type String is not supported")
                && d.message.contains("argument 0")
        ),
        "{e:?}"
    );
}
#[test]
fn storage_map_get_rejects_bytes_map_id() {
    let e = errs(r#"contract C { fn f(id: bytes) -> int { return storage_map_get(id, 1) } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map id type Bytes is not supported")
                && d.message.contains("argument 0")),
        "{e:?}"
    );
}

#[test]
fn storage_map_set_rejects_u64_map_id() {
    let e = errs(r#"contract C { fn f(id: u64) { storage_map_set(id, 1, 2) } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map id type U64 is not supported")
                && d.message.contains("argument 0")),
        "{e:?}"
    );
}
#[test]
fn storage_map_set_rejects_u256_map_id() {
    let e = errs(r#"contract C { fn f(id: u256) { storage_map_set(id, 1, 2) } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map id type U256 is not supported")
                && d.message.contains("argument 0")),
        "{e:?}"
    );
}
#[test]
fn storage_map_set_rejects_bytes32_map_id() {
    let e = errs(r#"contract C { fn f(id: bytes32) { storage_map_set(id, 1, 2) } }"#);
    assert!(
        e.iter().any(
            |d| d.message.contains("map id type Bytes32 is not supported")
                && d.message.contains("argument 0")
        ),
        "{e:?}"
    );
}
#[test]
fn storage_map_set_rejects_string_map_id() {
    let e = errs(r#"contract C { fn f() { storage_map_set("m", 1, 2) } }"#);
    assert!(
        e.iter().any(
            |d| d.message.contains("map id type String is not supported")
                && d.message.contains("argument 0")
        ),
        "{e:?}"
    );
}
#[test]
fn storage_map_set_rejects_bytes_map_id() {
    let e = errs(r#"contract C { fn f(id: bytes) { storage_map_set(id, 1, 2) } }"#);
    assert!(
        e.iter()
            .any(|d| d.message.contains("map id type Bytes is not supported")
                && d.message.contains("argument 0")),
        "{e:?}"
    );
}

#[test]
fn storage_get_set_unaffected_by_map_id_restriction() {
    ok(r#"
contract C {
  fn f(a: Address, b: bool) {
    storage_set(1, 2)
    storage_set(a, 3)
    storage_set(b, 4)
    let x = storage_get(1)
    let y = storage_get(a)
  }
}
"#);
}
