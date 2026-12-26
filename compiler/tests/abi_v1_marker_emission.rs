use astrixa::abi::{AbiTarget, CompileOptions};
use astrixa::codegen::abi_marker::{self, AbiMarkerProfile, FeatureEntry};
use astrixa::pipeline::{assemble_wasm_bytes, compile_to_wat_with_options};
use wasmparser::{Parser, Payload};

fn compile_v0_wat(src: &str) -> String {
    compile_to_wat_with_options(src, Some("m.ax"), CompileOptions::v0()).expect("v0 wat")
}
fn compile_v1_wat(src: &str) -> String {
    compile_to_wat_with_options(
        src,
        Some("m.ax"),
        CompileOptions::with_abi_target(AbiTarget::V1),
    )
    .expect("v1 wat")
}

fn custom_sections(wasm: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for payload in Parser::new(0).parse_all(wasm) {
        if let Payload::CustomSection(r) = payload.expect("parse") {
            out.push((r.name().to_string(), r.data().to_vec()));
        }
    }
    out
}

#[test]
fn payload_encoding_exact_empty_feature_vector() {
    // Frozen §20 vector: 12-byte payload for v1.0, no features, strict flag set.
    let payload = vec![
        0x41, 0x58, 0x41, 0x42, 0x31, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
    ];
    // Build via direct known-good encoding path: section wrapper around this payload must match.
    let section = abi_marker::encode_custom_section(&payload);
    let mut expected = vec![0x00, 0x18, 0x0B];
    expected.extend_from_slice(b"astrixa.abi");
    expected.extend_from_slice(&payload);
    assert_eq!(section, expected);
}

#[test]
fn approved_u64_profile_payload_and_section() {
    let profile = AbiMarkerProfile::u64_i64_slice_v1_minimal();
    let payload = abi_marker::encode_axab1_payload(&profile).expect("payload");
    assert_eq!(
        payload,
        vec![
            0x41, 0x58, 0x41, 0x42, 0x31, 0x01, 0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x01, 0x00,
            0x06, 0x00
        ]
    );
    let section = abi_marker::encode_custom_section(&payload);
    assert_eq!(section[0], 0x00); // custom section id
    assert_eq!(section[1], 0x1C); // section size: 1(name len)+11(name)+16(payload)=28=0x1C
    assert_eq!(section[2], 0x0B); // name len
    assert_eq!(&section[3..14], b"astrixa.abi");
    assert_eq!(&section[14..], payload.as_slice());
}

#[test]
fn v1_binary_has_exactly_one_marker_no_v1_imports() {
    let src = "fn main() { println(1) }\n";
    let wat = compile_v1_wat(src);
    let bytes = assemble_wasm_bytes(&wat, CompileOptions::with_abi_target(AbiTarget::V1))
        .expect("wasm bytes");
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("valid wasm");
    let sections = custom_sections(&bytes);
    let markers: Vec<_> = sections
        .iter()
        .filter(|(n, _)| n == "astrixa.abi")
        .collect();
    assert_eq!(markers.len(), 1);
    assert_eq!(
        markers[0].1,
        vec![
            0x41, 0x58, 0x41, 0x42, 0x31, 0x01, 0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x01, 0x00,
            0x06, 0x00
        ]
    );
    // no v1 imports in this module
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
fn v0_binary_has_no_marker_and_wat_unchanged() {
    let src = "fn main() { println(1) }\n";
    let wat1 = compile_v0_wat(src);
    let wat2 = compile_v0_wat(src);
    assert_eq!(wat1, wat2, "v0 WAT must remain deterministic/unchanged");
    assert!(!wat1.contains("astrixa.abi"));
    assert!(!wat1.contains("astrixa:v1"));
    let bytes = assemble_wasm_bytes(&wat1, CompileOptions::v0()).expect("v0 wasm");
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .expect("valid wasm");
    let sections = custom_sections(&bytes);
    assert!(sections.iter().all(|(n, _)| n != "astrixa.abi"));
}

#[test]
fn rejects_feature_7_claim() {
    let mut bad = AbiMarkerProfile::u64_i64_slice_v1_minimal();
    bad.required.push(FeatureEntry {
        id: 7,
        min_minor: 0,
    });
    let err = abi_marker::encode_axab1_payload(&bad).expect_err("feature 7 must be rejected");
    assert!(err.to_string().contains("feature 7"));
}

#[test]
fn rejects_duplicate_feature_id_and_overlap() {
    let dup = AbiMarkerProfile {
        abi_major: 1,
        abi_minor: 0,
        required: vec![
            FeatureEntry {
                id: 1,
                min_minor: 0,
            },
            FeatureEntry {
                id: 1,
                min_minor: 0,
            },
        ],
        optional: vec![],
    };
    assert!(abi_marker::encode_axab1_payload(&dup).is_err());
    let overlap = AbiMarkerProfile {
        abi_major: 1,
        abi_minor: 0,
        required: vec![FeatureEntry {
            id: 1,
            min_minor: 0,
        }],
        optional: vec![FeatureEntry {
            id: 1,
            min_minor: 0,
        }],
    };
    assert!(abi_marker::encode_axab1_payload(&overlap).is_err());
}

#[test]
fn rejects_unknown_feature_id_and_bad_minor() {
    let unknown = AbiMarkerProfile {
        abi_major: 1,
        abi_minor: 0,
        required: vec![FeatureEntry {
            id: 99,
            min_minor: 0,
        }],
        optional: vec![],
    };
    assert!(abi_marker::encode_axab1_payload(&unknown)
        .unwrap_err()
        .to_string()
        .contains("unknown feature id"));
    let bad_minor = AbiMarkerProfile {
        abi_major: 1,
        abi_minor: 0,
        required: vec![FeatureEntry {
            id: 1,
            min_minor: 1,
        }],
        optional: vec![],
    };
    assert!(abi_marker::encode_axab1_payload(&bad_minor)
        .unwrap_err()
        .to_string()
        .contains("min_minor"));
}

#[test]
fn rejects_unsupported_profile_shape() {
    let wrong = AbiMarkerProfile {
        abi_major: 1,
        abi_minor: 0,
        required: vec![FeatureEntry {
            id: 6,
            min_minor: 0,
        }],
        optional: vec![],
    };
    let err = abi_marker::encode_axab1_payload(&wrong).expect_err("wrong profile");
    assert!(err.to_string().contains("u64_i64_slice_v1_minimal"));
}
