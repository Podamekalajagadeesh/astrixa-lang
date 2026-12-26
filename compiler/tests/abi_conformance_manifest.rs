//! ABI conformance manifest parity checks (M1-C Phase 1).
//!
//! The JSON manifest is observational (runtime/profile/import observations).
//! Canonical compiler metadata remains in `compiler/src/stdlib.rs` and must not
//! be redefined by the manifest.

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn load_manifest() -> Value {
    let path = repo_root().join("spec/abi-conformance.v0.json");
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} should be readable: {e}", path.display()));
    serde_json::from_str(&raw).expect("manifest must be valid JSON")
}

fn expected_wasm_type(t: &str) -> Option<&'static str> {
    match t {
        "i32" => Some("i32"),
        _ => None,
    }
}

#[test]
fn manifest_matches_compiler_metadata_contract() {
    let m = load_manifest();
    assert_eq!(m["schema"], "astrixa.abi-conformance.v0");
    assert_eq!(m["abi_version"], "v0-legacy-observed");

    // Compiler canonical metadata invariants (source of truth).
    astrixa::stdlib::validate_metadata_consistency().expect("stdlib metadata must be consistent");

    let source_names: BTreeSet<String> = astrixa::stdlib::STDLIB_FUNCTIONS
        .iter()
        .map(|f| f.name.to_string())
        .collect();
    assert_eq!(source_names.len(), 39);

    let known: BTreeSet<String> = astrixa::stdlib::KNOWN_CODEGEN_IMPORTS
        .iter()
        .map(|k| k.symbol.to_string())
        .collect();
    let internal: BTreeSet<String> = astrixa::stdlib::INTERNAL_IMPORTS
        .iter()
        .map(|k| k.symbol.to_string())
        .collect();
    let observed_runtime_only: BTreeSet<String> = astrixa::stdlib::OBSERVED_RUNTIME_IMPORTS
        .iter()
        .map(|k| k.symbol.to_string())
        .collect();

    // Internal imports are not source builtins.
    for sym in &internal {
        assert!(
            !source_names.contains(sym),
            "internal import {sym} must not be source builtin"
        );
    }
    // Runtime-only observations are not source APIs.
    for sym in &observed_runtime_only {
        assert!(
            !source_names.contains(sym),
            "runtime-only import {sym} must not be source builtin"
        );
        assert!(
            !known.contains(sym),
            "runtime-only import {sym} must not be compiler-known codegen symbol"
        );
    }

    // Known import coverage vs manifest runtime observations/exceptions.
    let mut manifest_symbols = BTreeSet::new();
    let runtimes = m["runtimes"].as_array().expect("runtimes array");
    assert!(!runtimes.is_empty());
    for rt in runtimes {
        let imports = rt["observed_env_imports"]
            .as_array()
            .expect("observed_env_imports array");
        for imp in imports {
            let sym = imp["symbol"].as_str().expect("symbol string").to_string();
            manifest_symbols.insert(sym.clone());
            // If compiler knows this symbol, manifest signature should match compiler-known signature
            // unless the observation is explicitly marked as signature-incompatible (known drift).
            if let Some(k) = astrixa::stdlib::known_codegen_import(&sym) {
                let params = imp["params"].as_array().expect("params array");
                let results = imp["results"].as_array().expect("results array");
                let mp: Vec<&str> = params
                    .iter()
                    .map(|v| v.as_str().expect("param type"))
                    .collect();
                let mr: Vec<&str> = results
                    .iter()
                    .map(|v| v.as_str().expect("result type"))
                    .collect();
                let cp: Vec<&str> = k
                    .decl
                    .params
                    .iter()
                    .map(|p| match p {
                        astrixa::stdlib::WasmVal::I32 => "i32",
                    })
                    .collect();
                let cr: Vec<&str> = k
                    .decl
                    .results
                    .iter()
                    .map(|r| match r {
                        astrixa::stdlib::WasmVal::I32 => "i32",
                    })
                    .collect();
                let compat = imp["signature_compatible_with_compiler"]
                    .as_str()
                    .unwrap_or("yes-if-compiler-known");
                if compat == "no" {
                    assert!(
                        mp != cp || mr != cr,
                        "manifest marks {sym} as signature-incompatible but signatures match in {}",
                        rt["id"].as_str().unwrap_or("?")
                    );
                } else {
                    assert_eq!(
                        mp,
                        cp,
                        "manifest param signature drift for {sym} in {}",
                        rt["id"].as_str().unwrap_or("?")
                    );
                    assert_eq!(
                        mr,
                        cr,
                        "manifest result signature drift for {sym} in {}",
                        rt["id"].as_str().unwrap_or("?")
                    );
                }
                for t in mp.iter().chain(mr.iter()) {
                    assert!(
                        expected_wasm_type(t).is_some(),
                        "unsupported wasm type {t} for {sym}"
                    );
                }
            } else {
                // Non-compiler-known symbols must be explicitly classified as legacy/runtime-only observations.
                let is_runtime_only = observed_runtime_only.contains(&sym);
                let is_legacy_runtime_only = matches!(sym.as_str(), "print" | "println");
                assert!(
                    is_runtime_only || is_legacy_runtime_only,
                    "manifest has unknown non-observed symbol {sym}"
                );
            }
        }
    }

    // Every compiler-known symbol must appear in manifest observations or be explicitly no-direct import/runtime-omitted by design.
    // Current v0 manifest requires all codegen-known symbols to be observed in at least one runtime, except none.
    for k in astrixa::stdlib::KNOWN_CODEGEN_IMPORTS {
        assert!(
            manifest_symbols.contains(k.symbol),
            "compiler-known symbol {} missing from manifest observations",
            k.symbol
        );
    }

    // Manifest must not silently redefine source builtin metadata: for any observed compiler-known symbol that is source-callable,
    // it must correspond to canonical stdlib metadata (name/signature/reachability) rather than inventing a new API shape.
    for k in astrixa::stdlib::KNOWN_CODEGEN_IMPORTS {
        if let Some(f) = astrixa::stdlib::get_stdlib_info(k.symbol) {
            // reachable mapping symbols should match source callability.
            assert_eq!(
                k.source_reachable,
                astrixa::stdlib::is_source_callable(f.name),
                "reachability drift for {}",
                f.name
            );
        } else {
            // Non-source symbols are only allowed for internal imports, known variant symbols from source builtins,
            // or explicitly known legacy unreachable mapping.
            let is_internal = astrixa::stdlib::internal_import(k.symbol).is_some();
            let is_variant =
                astrixa::stdlib::STDLIB_FUNCTIONS
                    .iter()
                    .any(|f| match &f.abi.wasm_mapping {
                        astrixa::stdlib::WasmImportMapping::Variants(v) => {
                            v.variants.iter().any(|vv| vv.symbol == k.symbol)
                        }
                        _ => false,
                    });
            assert!(
                is_internal || is_variant || !k.source_reachable,
                "unknown source-redefining symbol {}",
                k.symbol
            );
        }
    }

    // No-direct-import source builtins must be explicitly represented as exceptions.
    let exceptions = m["known_compatibility_exceptions"]
        .as_array()
        .expect("exceptions array");
    let mut exception_symbols = BTreeSet::new();
    for ex in exceptions {
        if let Some(s) = ex["symbol"].as_str() {
            exception_symbols.insert(s.to_string());
        }
        if let Some(arr) = ex["symbols"].as_array() {
            for s in arr {
                exception_symbols.insert(s.as_str().expect("symbol").to_string());
            }
        }
    }

    // Every source builtin is accounted for: fixed/variant mappings must be observed via compiler-known symbols;
    // no-direct-import builtins must be explicitly listed as exceptions.
    for f in astrixa::stdlib::STDLIB_FUNCTIONS {
        match &f.abi.wasm_mapping {
            astrixa::stdlib::WasmImportMapping::Fixed(_fx) => {
                let sym = f.name;
                assert!(
                    manifest_symbols.contains(sym),
                    "source builtin {} missing from manifest observations",
                    f.name
                );
            }
            astrixa::stdlib::WasmImportMapping::Variants(v) => {
                for vv in v.variants {
                    assert!(
                        manifest_symbols.contains(vv.symbol),
                        "source builtin {} variant {} missing from manifest observations",
                        f.name,
                        vv.symbol
                    );
                }
            }
            astrixa::stdlib::WasmImportMapping::NoDirectImport(_) => {
                assert!(
                    exception_symbols.contains(f.name),
                    "no-direct-import source builtin {} missing from manifest exceptions",
                    f.name
                );
            }
        }
    }
    for name in ["require", "assert", "revert"] {
        let f = astrixa::stdlib::get_stdlib_info(name).expect("source builtin");
        assert!(
            matches!(
                f.abi.wasm_mapping,
                astrixa::stdlib::WasmImportMapping::NoDirectImport(_)
            ),
            "{name} must remain no-direct-import"
        );
        assert!(
            exception_symbols.contains(name),
            "{name} must be documented in manifest exceptions"
        );
    }

    // web3.verify must remain source-unreachable and be called out.
    let w3v = astrixa::stdlib::get_stdlib_info("web3.verify").expect("web3.verify");
    assert!(!astrixa::stdlib::is_source_callable("web3.verify"));
    assert!(matches!(
        w3v.abi.callability,
        astrixa::stdlib::SourceCallability::CompileTimeRejected { .. }
    ));
    let w3v_known =
        astrixa::stdlib::known_codegen_import("web3.verify").expect("known codegen mapping");
    assert!(!w3v_known.source_reachable);
    assert!(exception_symbols.contains("web3.verify"));
    assert!(manifest_symbols.contains("web3.verify"));

    // print/println variants remain represented.
    for (name, variants) in [
        ("print", ["print_text", "print_int"]),
        ("println", ["println_text", "println_int"]),
    ] {
        let f = astrixa::stdlib::get_stdlib_info(name).expect(name);
        match &f.abi.wasm_mapping {
            astrixa::stdlib::WasmImportMapping::Variants(v) => {
                let syms: BTreeSet<String> =
                    v.variants.iter().map(|x| x.symbol.to_string()).collect();
                for vname in variants {
                    assert!(syms.contains(vname), "{name} missing variant {vname}");
                    assert!(
                        manifest_symbols.contains(vname),
                        "manifest missing variant {vname}"
                    );
                }
            }
            _ => panic!("{name} must remain variant-mapped"),
        }
    }

    // string_eq remains internal-only.
    assert!(!source_names.contains("string_eq"));
    assert!(internal.contains("string_eq"));
    assert!(manifest_symbols.contains("string_eq"));

    // Runtime-only contract imports are documented and not promoted.
    for sym in [
        "ai_ask",
        "web3_get_balance",
        "web3_transfer",
        "web3_call",
        "web3_gas_price",
    ] {
        assert!(observed_runtime_only.contains(sym));
        assert!(!source_names.contains(sym));
        assert!(exception_symbols.contains(sym));
    }
}
