//! Astrixcoin contract-language track checks.
//!
//! Goal 2 (this repo): make Astrixa able to express Astrix-chain / Astrix-coin
//! contracts. The chain/node itself is built separately.

use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::pipeline::{compile_to_wat, compile_to_wat_with_options};

#[test]
fn address_and_u256_types_are_recognized() {
    let src = "fn main(a: Address, v: u256) {\n    println(1)\n}\n";
    let wat =
        compile_to_wat(src, Some("test.ax".into())).expect("Address/u256 should parse/typecheck");
    assert!(wat.contains("(module"));
}

#[test]
fn u64_bytes32_and_bytes_are_recognized() {
    let wat = compile_to_wat_with_options(
        "fn main(x: u64, y: bytes32, z: bytes) {\n    println(1)\n}\n",
        Some("test.ax".into()),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect("u64/bytes32/bytes should be recognized with explicit ABI v1");
    assert!(wat.contains("(module"));
}

#[test]
fn contract_syntax_basic_subset_compiles() {
    let wat = compile_to_wat("contract C { fn f() { } }\n", Some("test.ax".into()))
        .expect("basic contract subset should compile");
    assert!(wat.contains("(func $C__f"));
}

#[test]
fn minimal_contract_compiles_as_state_and_methods() {
    let src = r#"
contract Counter {
  state value: u256
  state owner: Address

  fn init(new_owner: Address) {
    state.value = 0
    state.owner = new_owner
  }

  fn inc() {
    state.value = state.value + 1
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into())).expect("minimal contract should compile");
    assert!(wat.contains("(func $Counter__init"));
    assert!(wat.contains("(func $Counter__inc"));
}

#[test]
fn msg_sender_is_supported_inside_contract_methods() {
    let src = r#"
contract Ownable {
  state owner: Address
  fn init() {
    state.owner = msg.sender
  }
  fn is_owner() -> bool {
    return msg.sender == state.owner
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into()))
        .expect("msg.sender should work in contract methods");
    assert!(wat.contains("(func $Ownable__init"));
    assert!(wat.contains("(func $Ownable__is_owner"));
}

#[test]
fn contract_context_identifiers_outside_contract_are_not_implemented() {
    for (name, src) in [
        ("tx", "fn main() {\n    let s = tx\n    println(1)\n}\n"),
        (
            "block",
            "fn main() {\n    let s = block\n    println(1)\n}\n",
        ),
    ] {
        let err = compile_to_wat(src, Some("test.ax".into()))
            .expect_err("contract context should not be implemented");
        let msg = err.to_string();
        assert!(
            msg.contains(&format!("'{name}' is not declared")),
            "unexpected message for {name}: {msg}"
        );
        assert!(
            msg.contains("ASTRIXCOIN_ROADMAP.md") || msg.contains("0013"),
            "expected roadmap/RFC pointer for {name}, got: {msg}"
        );
    }
}

#[test]
fn msg_value_is_supported_inside_contract_methods() {
    let src = r#"
contract Vault {
  state last: u256
  fn deposit() {
    state.last = msg.value
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into()))
        .expect("msg.value should work in contract methods");
    assert!(wat.contains("(func $Vault__deposit"));
}

#[test]
fn require_and_msg_sender_compile_in_contract() {
    let src = r#"
contract Token {
  state owner: Address
  state supply: u256
  fn init() {
    owner = msg.sender
    supply = 0
  }
  fn mint(amount: u256) {
    require(msg.sender == owner, "only owner")
    supply = supply + amount
  }
}
"#;
    let wat =
        compile_to_wat(src, Some("test.ax".into())).expect("require/msg.sender should compile");
    assert!(wat.contains("(func $Token__mint"));
}

#[test]
fn block_context_is_supported_inside_contract_methods() {
    let src = r#"
contract Timed {
  state n: u256
  state miner: Address
  fn tick() {
    state.n = block.number + block.timestamp
    state.miner = block.coinbase
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into())).expect("block context should compile");
    assert!(wat.contains("(func $Timed__tick"));
}

#[test]
fn revert_compiles_in_contract() {
    let src = r#"
contract Guard {
  state owner: Address
  fn only_owner() {
    if msg.sender != state.owner {
      revert("only owner")
    }
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into())).expect("revert should compile");
    assert!(wat.contains("(func $Guard__only_owner"));
}

#[test]
fn nondeterministic_builtin_is_rejected_in_contract_method() {
    let src = r#"
contract Bad {
  state x: u256
  fn f() {
    let n = rand(10)
    x = n
  }
}
"#;
    let err = compile_to_wat(src, Some("test.ax".into()))
        .expect_err("rand should be rejected in contracts");
    let msg = err.to_string();
    assert!(
        msg.contains("not allowed in contract methods"),
        "unexpected: {msg}"
    );
}

#[test]
fn tx_context_is_supported_inside_contract_methods() {
    let src = r#"
contract Meta {
  state origin: Address
  state gp: u256
  fn capture() {
    state.origin = tx.origin
    state.gp = tx.gas_price
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into())).expect("tx context should compile");
    assert!(wat.contains("(func $Meta__capture"));
}

#[test]
fn event_declaration_and_emit_compile_and_abi_includes_event() {
    let src = r#"
contract Token {
  state owner: Address
  event Transfer(from: Address, to: Address, amount: u256)
  fn init() { owner = msg.sender }
  fn send(to: Address, amount: u256) {
    require(msg.sender == owner, "only owner")
    emit(Transfer { from: msg.sender, to: to, amount: amount })
  }
}
"#;
    let (wat, abis) = astrixa::pipeline::compile_to_wat_and_abis(src, Some("test.ax".into()))
        .expect("event contract should compile");
    assert!(wat.contains("(func $Token__send"));
    let json = astrixa::pipeline::abis_to_json(&abis);
    assert!(
        json.contains("\"events\"") && json.contains("\"Transfer\""),
        "abi missing event: {json}"
    );
}

#[test]
fn storage_hooks_and_bytes32_compile_in_contract() {
    let src = r#"
contract Store {
  state last: u256
  state h: bytes32
  fn put() {
    storage_set(1, 42)
    last = storage_get(1)
    h = 0
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into())).expect("storage/bytes32 should compile");
    assert!(wat.contains("(func $Store__put"));
}

#[test]
fn emit_outside_contract_is_rejected() {
    let err = compile_to_wat("fn main() { emit(1) }\n", Some("test.ax".into()))
        .expect_err("emit outside contract should fail");
    let msg = err.to_string();
    assert!(
        msg.contains("only valid inside contract methods"),
        "unexpected: {msg}"
    );
}

#[test]
fn storage_hook_outside_contract_is_rejected() {
    let err = compile_to_wat("fn main() { storage_set(1, 2) }\n", Some("test.ax".into()))
        .expect_err("storage outside contract should fail");
    let msg = err.to_string();
    assert!(
        msg.contains("only valid inside contract methods"),
        "unexpected: {msg}"
    );
}

#[test]
fn map_state_compiles_with_storage_map_hooks() {
    let src = r#"
contract Ledger {
  state balances: map
  fn set(addr: Address, amount: u256) {
    balances[addr] = amount
  }
  fn get(addr: Address) -> int {
    return balances[addr]
  }
}
"#;
    let wat = compile_to_wat(src, Some("test.ax".into())).expect("map state should compile");
    assert!(wat.contains("storage_map_get") || wat.contains("storage_map_set"));
}

#[test]
fn bytes_type_compiles_in_contract_signature() {
    let wat = compile_to_wat(
        r#"
        contract BlobStore {
            state owner: Address

            fn save(data: bytes) -> bytes {
                return data
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("bytes should be recognized as MVP contract type");
    assert!(wat.contains("(func $BlobStore__save"));
}

#[test]
fn contract_abi_includes_wasm_names_and_map_bytes_types() {
    let src = r#"
contract Token {
  state balances: map
  state owner: Address
  event Transfer(to: Address, amount: u256)
  fn mint(to: Address, amount: u256, data: bytes) { emit(Transfer { to: to, amount: amount }) }
  export fn get_owner() -> Address { return owner }
}
"#;
    let (_wat, abis) =
        astrixa::pipeline::compile_to_wat_and_abis(src, Some("test.ax".into())).expect("compile");
    assert_eq!(abis.len(), 1);
    let abi = &abis[0];
    assert_eq!(abi.name, "Token");
    assert!(abi
        .state
        .iter()
        .any(|f| f.name == "balances" && f.ty == "Map"));
    assert!(abi.events.iter().any(|e| e.name == "Transfer"));
    let mint = abi.methods.iter().find(|m| m.name == "mint").expect("mint");
    assert_eq!(mint.wasm_name, "Token__mint");
    assert_eq!(mint.signature, "mint(Address,U256,Bytes)");
    assert!(mint.selector.starts_with("0x"));
    assert!(mint
        .params
        .iter()
        .any(|p| p.name == "data" && p.ty == "Bytes"));
    let get_owner = abi
        .methods
        .iter()
        .find(|m| m.name == "get_owner")
        .expect("get_owner");
    assert!(get_owner.exported);
    assert_eq!(get_owner.wasm_name, "Token__get_owner");
    assert_eq!(get_owner.signature, "get_owner()");
    let transfer = abi
        .events
        .iter()
        .find(|e| e.name == "Transfer")
        .expect("Transfer");
    assert_eq!(transfer.signature, "Transfer(Address,U256)");
    assert!(transfer.selector.starts_with("0x"));
}

#[test]
fn gas_left_builtin_compiles_in_contract() {
    let wat = compile_to_wat(
        r#"
        contract GasMeter {
            fn remaining() -> int {
                return gas_left()
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("gas_left should compile");
    assert!(wat.contains("call $gas_left"));
}

#[test]
fn gas_charge_builtin_compiles_and_typechecks() {
    let wat = compile_to_wat(
        r#"
        contract GasMeter {
            fn burn() {
                gas_charge(10)
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("gas_charge should compile");
    assert!(wat.contains("(import \"env\" \"gas_charge\""));
    assert!(wat.contains("call $gas_charge"));

    let err = compile_to_wat(
        r#"
        contract GasMeter {
            fn burn() {
                gas_charge("x")
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect_err("gas_charge should reject non-int");
    let msg = err.to_string();
    assert!(
        msg.contains("gas_charge") && msg.contains("integer"),
        "unexpected: {msg}"
    );
}

#[test]
fn contract_internal_method_call_compiles() {
    let wat = compile_to_wat(
        r#"
        contract Wallet {
            state owner: Address

            fn only_owner() {
                require(msg.sender == owner, "only owner")
            }

            fn ping() {
                only_owner()
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("internal contract method call should compile");
    assert!(wat.contains("call $Wallet__only_owner"));
}

#[test]
fn require_one_arg_assert_and_hex_literal_compile() {
    let wat = compile_to_wat(
        r#"
        contract C {
            fn f() {
                require(true)
                assert(1 == 1)
                let x: u256 = 0xff
                if x == 255 {
                    require(true, "ok")
                }
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("require/assert/hex should compile");
    assert!(wat.contains("(func $C__f"));
}

#[test]
fn bytes_state_field_compiles_with_len_and_index() {
    let wat = compile_to_wat(
        r#"
        contract Blob {
            state data: bytes
            fn size() -> int { return len(data) }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("bytes state field should compile");
    assert!(wat.contains("(func $Blob__size"));
}

#[test]
fn revert_without_message_compiles() {
    let wat = compile_to_wat(
        r#"
        contract C {
            fn f() { revert() }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("revert() should compile");
    assert!(wat.contains("(func $C__f"));
}

#[test]
fn loop_emits_intrinsic_gas_charge() {
    let wat = compile_to_wat(
        r#"
        contract C {
            fn f() {
                let i = 0
                while (i < 3) {
                    i = i + 1
                }
            }
        }
        "#,
        Some("test.ax".into()),
    )
    .expect("loop contract should compile");
    // method entry + loop body charge
    assert!(wat.contains("(import \"env\" \"gas_charge\""));
    assert!(
        wat.matches("call $gas_charge").count() >= 2,
        "expected entry+loop gas charges: {wat}"
    );
}
