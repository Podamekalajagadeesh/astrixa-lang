use astrixa::stdlib::{
    self, AbiFeatureSupport, AbiLogicalCarrier, AbiParamLayout, AbiPhysicalWasmType,
    AbiReturnLayout, AbiSpecMaturity, AbiV1Availability, AbiV1ByteOrder, AbiV1ErrorCategory,
    AbiV1LanguageType, AbiV1MemoryRepresentation, AbiV1SymbolKind, AbiV1ValidationRule,
    AbiVersionId, ABI_V1_CONVERSION_SIGNATURES, ABI_V1_PARAM_BYTES, ABI_V1_PARAM_INT,
    ABI_V1_PARAM_U64, ABI_V1_RET_BYTES, ABI_V1_RET_INT, ABI_V1_RET_U64, ABI_V1_SAMPLE_SIGNATURES,
    ABI_V1_TYPE_ADDRESS, ABI_V1_TYPE_BYTES, ABI_V1_TYPE_BYTES32, ABI_V1_TYPE_INT,
    ABI_V1_TYPE_STRING_V0, ABI_V1_TYPE_U256, ABI_V1_TYPE_U64, ABI_V1_VERSION_DECL,
    STDLIB_FUNCTIONS,
};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn version_identity_is_independent_of_maturity() {
    assert_eq!(ABI_V1_VERSION_DECL.version, AbiVersionId::V1);
    assert_eq!(ABI_V1_VERSION_DECL.major, 1);
    assert_eq!(ABI_V1_VERSION_DECL.minor, 0);
    assert_eq!(
        ABI_V1_VERSION_DECL.maturity,
        AbiSpecMaturity::MetadataScaffolded
    );
    // Version identity does not encode maturity.
    assert_ne!(
        format!("{:?}", ABI_V1_VERSION_DECL.version),
        format!("{:?}", ABI_V1_VERSION_DECL.maturity)
    );
}

#[test]
fn feature_support_is_independently_represented() {
    let f = ABI_V1_VERSION_DECL.features;
    assert!(f
        .iter()
        .any(|d| d.feature == astrixa::stdlib::AbiV1Feature::I64Carrier
            && d.support == AbiFeatureSupport::MetadataScaffolded
            && d.required));
    assert!(f.iter().any(
        |d| d.feature == astrixa::stdlib::AbiV1Feature::StableVersionNegotiation
            && d.support == AbiFeatureSupport::Deferred
            && d.required
    ));
}

#[test]
fn i64_is_one_physical_wasm_value() {
    assert_eq!(
        ABI_V1_PARAM_U64.layout,
        AbiParamLayout::Scalar(AbiPhysicalWasmType::I64)
    );
    assert_eq!(
        ABI_V1_PARAM_U64.layout.wasm_types(),
        &[AbiPhysicalWasmType::I64]
    );
    assert_eq!(ABI_V1_RET_U64.layout, AbiReturnLayout::ScalarI64);
    assert_eq!(ABI_V1_RET_U64.layout.wasm_type(), AbiPhysicalWasmType::I64);
    assert_eq!(
        ABI_V1_TYPE_U64.logical_carrier,
        AbiLogicalCarrier::ScalarI64
    );
}

#[test]
fn ptr_len_expands_to_two_i32_values_and_is_not_return_layout() {
    assert_eq!(ABI_V1_PARAM_BYTES.layout, AbiParamLayout::PtrLenI32I32);
    assert_eq!(
        ABI_V1_PARAM_BYTES.layout.wasm_types(),
        &[AbiPhysicalWasmType::I32, AbiPhysicalWasmType::I32]
    );
    // Return layout is pointer-to-length-prefixed object (single i32), not ptr_len.
    assert_eq!(ABI_V1_RET_BYTES.layout, AbiReturnLayout::PtrI32);
    assert_eq!(
        ABI_V1_RET_BYTES.layout.wasm_type(),
        AbiPhysicalWasmType::I32
    );
}

#[test]
fn bytes_language_type_is_independent_of_arg_and_return_layouts() {
    assert_eq!(ABI_V1_TYPE_BYTES.language_type, AbiV1LanguageType::Bytes);
    assert_eq!(
        ABI_V1_PARAM_BYTES.type_desc.language_type,
        AbiV1LanguageType::Bytes
    );
    assert_eq!(
        ABI_V1_RET_BYTES.type_desc.language_type,
        AbiV1LanguageType::Bytes
    );
    // Same logical type, different call-convention layouts/ownership.
    assert_ne!(
        ABI_V1_PARAM_BYTES.layout.wasm_types(),
        &[ABI_V1_RET_BYTES.layout.wasm_type()]
    );
    assert_ne!(ABI_V1_PARAM_BYTES.ownership, ABI_V1_RET_BYTES.ownership);
}

#[test]
fn fixed_object_sizes_alignment_and_empty_bytes_pointer_rules() {
    match ABI_V1_TYPE_ADDRESS.memory {
        AbiV1MemoryRepresentation::FixedByteObject {
            size_bytes,
            min_alignment_bytes,
        } => {
            assert_eq!(size_bytes, 20);
            assert_eq!(min_alignment_bytes, 4);
        }
        _ => panic!("address must be fixed object"),
    }
    match ABI_V1_TYPE_BYTES32.memory {
        AbiV1MemoryRepresentation::FixedByteObject {
            size_bytes,
            min_alignment_bytes,
        } => {
            assert_eq!(size_bytes, 32);
            assert_eq!(min_alignment_bytes, 4);
        }
        _ => panic!("bytes32 must be fixed object"),
    }
    match ABI_V1_TYPE_U256.memory {
        AbiV1MemoryRepresentation::FixedByteObject {
            size_bytes,
            min_alignment_bytes,
        } => {
            assert_eq!(size_bytes, 32);
            assert_eq!(min_alignment_bytes, 4);
        }
        _ => panic!("u256 must be fixed object"),
    }
    match ABI_V1_TYPE_BYTES.memory {
        AbiV1MemoryRepresentation::LengthPrefixedBytes {
            len_header_bytes,
            len_header_type,
            min_alignment_bytes,
            data_follows_header,
            pointer_targets_header,
        } => {
            assert_eq!(len_header_bytes, 4);
            assert_eq!(len_header_type, AbiPhysicalWasmType::I32);
            assert_eq!(min_alignment_bytes, 4);
            assert!(data_follows_header);
            assert!(pointer_targets_header);
        }
        _ => panic!("bytes must be length-prefixed object"),
    }
    // Empty Bytes still requires valid non-null pointer and bounds validation.
    assert!(ABI_V1_TYPE_BYTES
        .validations
        .contains(&AbiV1ValidationRule::PointerNonNullNonZero));
    assert!(ABI_V1_TYPE_BYTES
        .validations
        .contains(&AbiV1ValidationRule::BytesLenNonNegativeI32));
    assert!(ABI_V1_TYPE_BYTES
        .validations
        .contains(&AbiV1ValidationRule::BytesBoundsOverflowSafe));
    assert!(ABI_V1_TYPE_BYTES
        .validations
        .contains(&AbiV1ValidationRule::BoundsValidatedBeforeAccess));
    assert_eq!(
        ABI_V1_TYPE_U256.canonical_memory_byte_order,
        AbiV1ByteOrder::BigEndian
    );
}

#[test]
fn stable_error_categories_and_symbol_availability_are_explicit() {
    let cats = [
        AbiV1ErrorCategory::WasmTrap,
        AbiV1ErrorCategory::CompileError,
        AbiV1ErrorCategory::RuntimeError,
        AbiV1ErrorCategory::CapabilityDenied,
        AbiV1ErrorCategory::InvalidAbiData,
        AbiV1ErrorCategory::InvalidConversion,
        AbiV1ErrorCategory::AllocationFailure,
    ];
    assert_eq!(cats.len(), 7);

    for sig in ABI_V1_SAMPLE_SIGNATURES {
        assert_eq!(sig.symbol_kind, AbiV1SymbolKind::DesignExample);
        assert_eq!(sig.availability, AbiV1Availability::DesignExampleOnly);
        assert!(!sig.source_reachable);
        assert_eq!(sig.version, AbiVersionId::V1);
        assert_eq!(sig.maturity, AbiSpecMaturity::MetadataScaffolded);
        assert!(sig.returns_single_value);
    }
}

#[test]
fn u256_limbs_remain_private_and_no_v1_reachability_claims() {
    let u256_debug = format!("{:?}", ABI_V1_TYPE_U256);
    assert!(!u256_debug.to_lowercase().contains("limb"));

    let before_names: Vec<&str> = STDLIB_FUNCTIONS.iter().map(|f| f.name).collect();
    let before_known: Vec<&str> = stdlib::KNOWN_CODEGEN_IMPORTS
        .iter()
        .map(|k| k.symbol)
        .collect();
    for sig in ABI_V1_SAMPLE_SIGNATURES {
        assert!(!before_names.contains(&sig.name));
        assert!(!before_known.contains(&sig.name));
        assert!(stdlib::get_stdlib_info(sig.name).is_none());
        assert!(stdlib::known_codegen_import(sig.name).is_none());
    }
    stdlib::validate_metadata_consistency().expect("v0 metadata must remain consistent");
    assert_eq!(STDLIB_FUNCTIONS.len(), 43);
}

#[test]
fn v1_draft_schema_matches_refined_concepts_and_v0_unchanged() {
    let path = repo_root().join("spec/abi-conformance.v1.draft.json");
    let raw = fs::read_to_string(&path).expect("v1 draft schema readable");
    let m: Value = serde_json::from_str(&raw).expect("valid json");
    assert_eq!(m["schema"], "astrixa.abi-conformance.v1-draft");
    assert_eq!(m["status"], "design-scaffolding-not-implemented");
    assert_eq!(m["abi_v1_version_declaration"]["version"], "v1");
    assert_eq!(
        m["abi_v1_version_declaration"]["maturity"],
        "metadata_scaffolded"
    );
    assert_eq!(
        m["abi_v1_version_declaration"]["custom_section"],
        "astrixa.abi"
    );
    assert_eq!(
        m["abi_v1_version_declaration"]["import_namespace"],
        "astrixa:v1"
    );
    assert_eq!(
        m["function_calling_convention"]["returns"],
        "single_wasm_value_mvp_only"
    );
    assert_eq!(
        m["function_calling_convention"]["bytes_arg"]["wasm_types"],
        serde_json::json!(["i32", "i32"])
    );
    assert_eq!(
        m["function_calling_convention"]["bytes_return"]["wasm_type"],
        "i32"
    );
    assert_eq!(m["error_categories"][0], "wasm-trap");

    let samples = m["sample_signatures_metadata_only"]
        .as_array()
        .expect("samples");
    assert!(samples.iter().all(|s| s["source_reachable"] == false));
    assert!(samples.iter().all(|s| s["symbol_kind"] == "design_example"));
    assert!(samples
        .iter()
        .all(|s| s["availability"] == "design_example_only"));

    let v0 =
        fs::read_to_string(repo_root().join("spec/abi-conformance.v0.json")).expect("v0 readable");
    let v0j: Value = serde_json::from_str(&v0).expect("v0 json");
    assert_eq!(v0j["schema"], "astrixa.abi-conformance.v0");
    assert_eq!(v0j["abi_version"], "v0-legacy-observed");
}

#[test]
fn string_v0_legacy_is_distinct_from_bytes() {
    assert_eq!(
        ABI_V1_TYPE_STRING_V0.language_type,
        AbiV1LanguageType::StringV0Legacy
    );
    assert_eq!(
        ABI_V1_TYPE_STRING_V0.memory,
        AbiV1MemoryRepresentation::V0NullTerminatedString
    );
    assert_eq!(ABI_V1_TYPE_BYTES.language_type, AbiV1LanguageType::Bytes);
    assert_ne!(
        ABI_V1_TYPE_STRING_V0.logical_carrier,
        ABI_V1_TYPE_INT.logical_carrier
    ); // both not scalar-int; ptr vs scalar
    assert_eq!(
        ABI_V1_TYPE_INT.logical_carrier,
        AbiLogicalCarrier::ScalarI32
    );
}

#[test]
fn conversion_metadata_is_separate_unreachable_and_not_wired() {
    assert_eq!(ABI_V1_CONVERSION_SIGNATURES.len(), 2);
    let names: Vec<&str> = ABI_V1_CONVERSION_SIGNATURES
        .iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, vec!["int_to_u64", "u64_to_int"]);

    let stdlib_names: Vec<&str> = STDLIB_FUNCTIONS.iter().map(|f| f.name).collect();
    let known_imports: Vec<&str> = stdlib::KNOWN_CODEGEN_IMPORTS
        .iter()
        .map(|k| k.symbol)
        .collect();
    for sig in ABI_V1_CONVERSION_SIGNATURES {
        assert_eq!(sig.version, AbiVersionId::V1);
        // Compiler-recognized ABI v1 intrinsics (constant-fold only), not ABI v0 builtins/imports.
        assert_eq!(sig.maturity, AbiSpecMaturity::PartiallyImplemented);
        assert_eq!(sig.symbol_kind, AbiV1SymbolKind::SpecDeclaredFunction);
        assert_eq!(
            sig.availability,
            astrixa::stdlib::AbiV1Availability::PartiallyImplementedConstFoldOnly
        );
        assert!(sig.source_reachable); // source-callable by compiler under explicit ABI v1
        assert!(sig.returns_single_value);
        assert!(sig.capability.is_empty());
        assert_eq!(
            sig.determinism,
            astrixa::stdlib::DeterminismClass::Deterministic
        );
        assert!(sig.notes.to_lowercase().contains("compiler-recognized"));
        assert!(sig.notes.contains("explicit ABI v1 only"));
        assert!(sig.notes.contains("InvalidConversion"));
        assert!(sig.notes.to_lowercase().contains("compile-time"));
        assert!(sig
            .notes
            .to_lowercase()
            .contains("non-constant runtime execution not implemented"));

        // Not ABI v0 stdlib / not host-WASM import surfaces.
        assert!(
            !stdlib_names.contains(&sig.name),
            "conversion must not be in STDLIB_FUNCTIONS: {}",
            sig.name
        );
        assert!(
            !known_imports.contains(&sig.name),
            "conversion must not be in KNOWN_CODEGEN_IMPORTS: {}",
            sig.name
        );
        assert!(
            stdlib::get_stdlib_info(sig.name).is_none(),
            "conversion must not resolve as stdlib: {}",
            sig.name
        );
        assert!(
            stdlib::known_codegen_import(sig.name).is_none(),
            "conversion must not resolve as codegen import: {}",
            sig.name
        );
    }

    for v1 in ABI_V1_SAMPLE_SIGNATURES
        .iter()
        .chain(ABI_V1_CONVERSION_SIGNATURES.iter())
    {
        assert!(!stdlib_names.contains(&v1.name));
        assert!(!known_imports.contains(&v1.name));
    }
}

#[test]
fn conversion_metadata_signatures_match_frozen_checked_ranges() {
    let int_to_u64 = ABI_V1_CONVERSION_SIGNATURES
        .iter()
        .find(|s| s.name == "int_to_u64")
        .expect("int_to_u64");
    assert_eq!(int_to_u64.params.len(), 1);
    assert_eq!(int_to_u64.returns.len(), 1);
    assert_eq!(int_to_u64.params[0], ABI_V1_PARAM_INT);
    assert_eq!(int_to_u64.returns[0], ABI_V1_RET_U64);
    assert_eq!(
        int_to_u64.params[0].layout,
        AbiParamLayout::Scalar(AbiPhysicalWasmType::I32)
    );
    assert_eq!(int_to_u64.returns[0].layout, AbiReturnLayout::ScalarI64);
    assert!(int_to_u64.notes.contains("0..=2147483647"));

    let u64_to_int = ABI_V1_CONVERSION_SIGNATURES
        .iter()
        .find(|s| s.name == "u64_to_int")
        .expect("u64_to_int");
    assert_eq!(u64_to_int.params.len(), 1);
    assert_eq!(u64_to_int.returns.len(), 1);
    assert_eq!(u64_to_int.params[0], ABI_V1_PARAM_U64);
    assert_eq!(u64_to_int.returns[0], ABI_V1_RET_INT);
    assert_eq!(
        u64_to_int.params[0].layout,
        AbiParamLayout::Scalar(AbiPhysicalWasmType::I64)
    );
    assert_eq!(u64_to_int.returns[0].layout, AbiReturnLayout::ScalarI32);
    assert!(u64_to_int.notes.contains("0..=2147483647"));
}

#[test]
fn conversion_metadata_does_not_change_v0_metadata_consistency() {
    let before = STDLIB_FUNCTIONS.len();
    let before_imports = stdlib::KNOWN_CODEGEN_IMPORTS.len();
    assert_eq!(ABI_V1_CONVERSION_SIGNATURES.len(), 2);
    assert_eq!(STDLIB_FUNCTIONS.len(), before);
    assert_eq!(stdlib::KNOWN_CODEGEN_IMPORTS.len(), before_imports);
    stdlib::validate_metadata_consistency()
        .expect("v0 metadata must remain consistent after conversion metadata addition");
}
