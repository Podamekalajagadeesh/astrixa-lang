//! M1-C Phase 2: generated WASM import conformance.
//!
//! Compiles representative ASTRIXA sources, parses the emitted module imports
//! structurally (wasmparser), and compares them to canonical compiler ABI
//! metadata in `compiler/src/stdlib.rs`.
//!
//! This does not validate runtime behavior or runtime import presence.

use astrixa::pipeline::compile_to_wat;
use astrixa::stdlib::{self, WasmVal};
use std::collections::BTreeSet;
use wasmparser::{Parser, Payload, TypeRef, ValType};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ImportSig {
    module: String,
    name: String,
    params: Vec<String>,
    results: Vec<String>,
}

fn val_ty(v: ValType) -> String {
    match v {
        ValType::I32 => "i32".to_string(),
        ValType::I64 => "i64".to_string(),
        ValType::F32 => "f32".to_string(),
        ValType::F64 => "f64".to_string(),
        other => format!("{other:?}"),
    }
}

fn wasm_val(v: WasmVal) -> &'static str {
    match v {
        WasmVal::I32 => "i32",
    }
}

fn parse_imports(wat: &str) -> Vec<ImportSig> {
    let wasm = wat::parse_str(wat).expect("generated WAT should encode to wasm");
    let mut imports = Vec::new();
    let mut func_types: Vec<(Vec<ValType>, Vec<ValType>)> = Vec::new();

    for payload in Parser::new(0).parse_all(&wasm) {
        match payload.expect("valid wasm payload") {
            Payload::TypeSection(reader) => {
                for ty in reader.into_iter_err_on_gc_types() {
                    let ty = ty.expect("type");
                    let params = ty.params().to_vec();
                    let results = ty.results().to_vec();
                    func_types.push((params, results));
                }
            }
            Payload::ImportSection(reader) => {
                for imp in reader.into_imports() {
                    let imp = imp.expect("import");
                    if let TypeRef::Func(type_idx) = imp.ty {
                        let (params, results) = func_types
                            .get(type_idx as usize)
                            .cloned()
                            .expect("function import type index");
                        imports.push(ImportSig {
                            module: imp.module.to_string(),
                            name: imp.name.to_string(),
                            params: params.into_iter().map(val_ty).collect(),
                            results: results.into_iter().map(val_ty).collect(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    imports
}

fn expected_for_symbol(symbol: &str) -> ImportSig {
    let k = stdlib::known_codegen_import(symbol)
        .unwrap_or_else(|| panic!("symbol {symbol} missing from canonical KNOWN_CODEGEN_IMPORTS"));
    ImportSig {
        module: k.decl.module.to_string(),
        name: k.decl.name.to_string(),
        params: k
            .decl
            .params
            .iter()
            .copied()
            .map(wasm_val)
            .map(str::to_string)
            .collect(),
        results: k
            .decl
            .results
            .iter()
            .copied()
            .map(wasm_val)
            .map(str::to_string)
            .collect(),
    }
}

fn compile_imports(source: &str) -> Vec<ImportSig> {
    let wat = compile_to_wat(source, Some("test.ax")).expect("source should compile");
    parse_imports(&wat)
}

fn assert_imports_exact(source: &str, expected_symbols: &[&str]) {
    let actual = compile_imports(source);
    let expected: Vec<ImportSig> = expected_symbols
        .iter()
        .map(|s| expected_for_symbol(s))
        .collect();
    assert_eq!(actual, expected, "import mismatch for source:\n{source}");
}

#[test]
fn core_io_print_variants_and_input() {
    assert_imports_exact(r#"fn main() { print("hi") }"#, &["print_text"]);
    assert_imports_exact(r#"fn main() { print(1) }"#, &["print_int"]);
    assert_imports_exact(r#"fn main() { println("hi") }"#, &["println_text"]);
    assert_imports_exact(r#"fn main() { println(1) }"#, &["println_int"]);
    assert_imports_exact(
        r#"fn main() { let s = input() println(s) }"#,
        &["input", "println_text"],
    );
}

#[test]
fn core_ops_len_panic_exit() {
    assert_imports_exact(
        r#"fn main() { println(len("abc")) }"#,
        &["len", "println_int"],
    );
    assert_imports_exact(r#"fn main() { panic("boom") }"#, &["panic"]);
    assert_imports_exact(r#"fn main() { exit(0) }"#, &["exit"]);
    // String utilities are internal WASM helpers, not host imports. Only the
    // result consumer's import should appear.
    assert_imports_exact(
        r#"fn main() { println(string.contains("abc", "b")) }"#,
        &["println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(string.starts_with("abc", "a")) }"#,
        &["println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(string.ends_with("abc", "c")) }"#,
        &["println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(string.trim(" abc ")) }"#,
        &["println_text"],
    );
}

#[test]
fn math_imports() {
    assert_imports_exact(
        r#"fn main() { println(abs(0 - 1)) }"#,
        &["abs", "println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(pow(2, 3)) }"#,
        &["pow", "println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(sqrt(9)) }"#,
        &["println_int", "sqrt"],
    );
    assert_imports_exact(
        r#"fn main() { println(min(1, 2)) }"#,
        &["min", "println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(max(1, 2)) }"#,
        &["max", "println_int"],
    );
}

#[test]
fn time_random_sleep_imports() {
    assert_imports_exact(r#"fn main() { println(time()) }"#, &["println_int", "time"]);
    assert_imports_exact(
        r#"fn main() { println(rand(10)) }"#,
        &["println_int", "rand"],
    );
    assert_imports_exact(r#"fn main() { sleep(1) }"#, &["sleep"]);
}

#[test]
fn crypto_imports() {
    assert_imports_exact(
        r#"fn main() { println(hash("x")) }"#,
        &["hash", "println_text"],
    );
    assert_imports_exact(
        r#"fn main() { println(sha256("x")) }"#,
        &["println_text", "sha256"],
    );
    assert_imports_exact(
        r#"fn main() { println(keccak("x")) }"#,
        &["keccak", "println_text"],
    );
}

#[test]
fn ai_imports() {
    assert_imports_exact(
        r#"fn main() { println(ai.generate("p")) }"#,
        &["ai.generate", "println_text"],
    );
    assert_imports_exact(
        r#"fn main() { println(ai.embed("p")) }"#,
        &["ai.embed", "println_text"],
    );
    assert_imports_exact(
        r#"fn main() { println(ai.classify("p")) }"#,
        &["ai.classify", "println_text"],
    );
}

#[test]
fn filesystem_imports() {
    assert_imports_exact(
        r#"fn main() { println(fs.read("a.txt")) }"#,
        &["fs.read", "println_text"],
    );
    assert_imports_exact(
        r#"fn main() { println(fs.write("a.txt", "v")) }"#,
        &["fs.write", "println_int"],
    );
    assert_imports_exact(
        r#"fn main() { println(fs.delete("a.txt")) }"#,
        &["fs.delete", "println_int"],
    );
}

#[test]
fn web3_imports() {
    assert_imports_exact(
        r#"fn main() { println(web3.wallet()) }"#,
        &["println_text", "web3.wallet"],
    );
    assert_imports_exact(
        r#"fn main() { println(web3.sign("m")) }"#,
        &["println_text", "web3.sign"],
    );
    assert_imports_exact(
        r#"fn main() { println(web3.keccak("m")) }"#,
        &["println_text", "web3.keccak"],
    );
    assert_imports_exact(
        r#"fn main() { println(web3.balance("0x1")) }"#,
        &["println_int", "web3.balance"],
    );
    assert_imports_exact(
        r#"fn main() { println(web3.send("tx")) }"#,
        &["println_text", "web3.send"],
    );
}

#[test]
fn internal_and_experimental_imports() {
    // string_eq is internal compiler-emitted import (not source builtin).
    assert_imports_exact(
        r#"fn main() { let a = "a" let b = "b" if a == b { println(1) } else { println(0) } }"#,
        &["println_int", "string_eq"],
    );
    // Contract-only hooks (compiler enforces contract-method context).
    let src = r#"
contract C {
    state n: int
    event Ping(v: int)
    fn run() {
        let x = storage_get(1)
        storage_set(1, x + 1)
        let m = storage_map_get(1, 2)
        storage_map_set(1, 2, m + 1)
        gas_charge(1)
        let g = gas_left()
        emit(Ping { v: g })
    }
}
"#;
    let actual = compile_imports(src);
    let names: BTreeSet<String> = actual.iter().map(|i| i.name.clone()).collect();
    for expected in [
        "emit",
        "gas_charge",
        "gas_left",
        "storage_get",
        "storage_map_get",
        "storage_map_set",
        "storage_set",
    ] {
        assert!(names.contains(expected), "missing {expected} in {names:?}");
    }
}

#[test]
fn emit_import_from_contract_event() {
    let src = r#"
contract C {
    state n: int
    event Ping(v: int)
    fn run() {
        emit(Ping { v: 1 })
    }
}
"#;
    let actual = compile_imports(src);
    assert!(
        actual.iter().any(|i| i == &expected_for_symbol("emit")),
        "emit import missing: {actual:?}"
    );
    // no direct import for require/assert/revert in this fixture
    assert!(!actual
        .iter()
        .any(|i| i.name == "require" || i.name == "assert" || i.name == "revert"));
}

#[test]
fn require_assert_revert_have_no_direct_imports() {
    let src = r#"
fn main() {
    require(true)
    assert(true)
    revert("nope")
}
"#;
    // lowered to control flow/panic; panic import is expected, but no require/assert/revert imports.
    let actual = compile_imports(src);
    let names: Vec<String> = actual.iter().map(|i| i.name.clone()).collect();
    assert!(
        names.contains(&"panic".to_string()),
        "panic expected: {names:?}"
    );
    assert!(!names.contains(&"require".to_string()));
    assert!(!names.contains(&"assert".to_string()));
    assert!(!names.contains(&"revert".to_string()));
}

#[test]
fn web3_verify_remains_source_unreachable() {
    let err = compile_to_wat(
        r#"fn main() { let x = web3.verify("m", "s") println(x) }"#,
        Some("test.ax"),
    )
    .expect_err("web3.verify must be compile-time rejected");
    let msg = err.to_string();
    assert!(
        msg.contains("web3.verify"),
        "error should mention web3.verify: {msg}"
    );
    assert!(
        msg.contains("cannot be called"),
        "error should report uncallable builtin: {msg}"
    );
}

#[test]
fn dedup_and_deterministic_ordering() {
    let src = r#"
fn main() {
    println("a")
    println("b")
    print("c")
    print("d")
    println(len("x"))
    println(len("yz"))
}
"#;
    let actual = compile_imports(src);
    // deduped
    let names: Vec<String> = actual.iter().map(|i| i.name.clone()).collect();
    let unique: BTreeSet<String> = names.iter().cloned().collect();
    assert_eq!(
        names.len(),
        unique.len(),
        "imports should be deduped: {names:?}"
    );
    // deterministic sorted by name (BTreeSet in codegen)
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(
        names, sorted,
        "import order must be deterministic/sorted: {names:?}"
    );
    assert_eq!(
        names,
        vec!["len", "print_text", "println_int", "println_text"]
    );
}

#[test]
fn selected_variant_signatures_match_canonical_metadata() {
    let actual = compile_imports(r#"fn main() { print(1) println("x") }"#);
    assert_eq!(
        actual,
        vec![
            expected_for_symbol("print_int"),
            expected_for_symbol("println_text")
        ]
    );
    // explicit signature checks
    let p = expected_for_symbol("print_int");
    assert_eq!(p.module, "env");
    assert_eq!(p.params, vec!["i32"]);
    assert!(p.results.is_empty());
}
