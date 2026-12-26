use astrixa::pipeline::{compile_to_wat, CompileError_};

fn errs(src: &str) -> Vec<astrixa::error::CompileError> {
    match compile_to_wat(src, Some("u64.ax")).unwrap_err() {
        CompileError_::Type(e) => e,
        CompileError_::Parse(e) => panic!("parse error: {e}"),
        CompileError_::Lowering(e) => panic!("lowering error: {e}"),
        CompileError_::Codegen(e) => panic!("codegen error: {e}"),
    }
}

fn parse_err(src: &str) -> astrixa::error::CompileError {
    match compile_to_wat(src, Some("u64.ax")).unwrap_err() {
        CompileError_::Parse(e) => e,
        CompileError_::Type(e) => panic!("expected parse error, got type errors: {e:?}"),
        CompileError_::Lowering(e) => panic!("expected parse error, got lowering error: {e:?}"),
        CompileError_::Codegen(e) => panic!("expected parse error, got codegen error: {e:?}"),
    }
}

#[test]
fn accepts_u64_literal_boundaries_decimal_and_hex() {
    // Parsing/lossless representation is frontend-only; execution is blocked by explicit diagnostic.
    for lit in [
        "0u64",
        "1u64",
        "2147483648u64",
        "4294967296u64",
        "9223372036854775808u64",
        "18446744073709551615u64",
        "0x8000000000000000u64",
        "0xffffffffffffffffu64",
        "0x0u64",
        "0x1u64",
    ] {
        let src = format!("fn main() {{\n  let x = {lit}\n}}\n");
        let e = errs(&src);
        assert!(
            e.iter()
                .any(|d| d.code == "AX-TYP-0202"
                    && d.message.contains("ABI v1 U64 execution support")),
            "expected explicit U64 backend gate for {lit}, got: {e:?}"
        );
        assert!(
            !e.iter().any(|d| d.code == "AX-TYP-0001"),
            "U64 literal must not be rejected as Int-range literal: {lit} {e:?}"
        );
    }
}

#[test]
fn rejects_u64_decimal_overflow() {
    let e = parse_err("fn main() {\n  let x = 18446744073709551616u64\n}\n");
    assert!(e.message.contains("overflows u64"), "{e:?}");
}

#[test]
fn rejects_u64_hex_overflow() {
    let e = parse_err("fn main() {\n  let x = 0x10000000000000000u64\n}\n");
    assert!(e.message.contains("overflows u64"), "{e:?}");
}

#[test]
fn rejects_negative_u64_literal_and_unary_negation() {
    let e1 = errs("fn main() {\n  let x = -1u64\n}\n");
    assert!(
        e1.iter().any(|d| d.message.contains("cannot negate a U64")),
        "{e1:?}"
    );
    let e2 = errs("fn main() {\n  let x = 0u64\n  let y = -x\n}\n");
    assert!(
        e2.iter().any(|d| d.message.contains("cannot negate a U64")),
        "{e2:?}"
    );
}

#[test]
fn unsuffixed_int_literals_preserve_existing_behavior() {
    // Existing Int range and min literal behavior unchanged.
    let ok = compile_to_wat("fn main() {\n  let a = 0\n  let b = 2147483647\n  let c = -2147483648\n  println(a + b + c)\n}\n", Some("ok.ax"));
    assert!(ok.is_ok(), "{ok:?}");
}

#[test]
fn mixed_int_u64_operations_rejected_on_strict_u64_literal_path() {
    let e = errs("fn main() {\n  let a = 1u64\n  let b = a + 1\n}\n");
    assert!(
        e.iter().any(|d| d.code == "AX-TYP-0201"
            || d.message.contains("mixed Int/U64")
            || d.message.contains("U64 arithmetic")),
        "{e:?}"
    );
}

#[test]
fn mixed_int_u64_comparison_rejected_on_strict_u64_literal_path() {
    // Primary protection is the U64-literal frontend gate (ABI v1 execution not implemented).
    // Legacy ABI v0 nominal-U64 comparison behavior is preserved separately.
    let e = errs("fn main() {\n  let a = 1u64\n  if a < 2 { println(1) }\n}\n");
    assert!(e.iter().any(|d| d.code == "AX-TYP-0202"), "{e:?}");
}

#[test]
fn u64_literal_does_not_reach_i32_codegen() {
    // Must fail before codegen with explicit diagnostic (no silent truncation).
    let e = errs("fn main() {\n  let x = 18446744073709551615u64\n  println(1)\n}\n");
    assert!(e.iter().any(|d| d.code == "AX-TYP-0202"), "{e:?}");
}

#[test]
fn malformed_u64_suffix_is_parse_error() {
    // `1u64x` should not be parsed as a U64 literal.
    let _ = parse_err("fn main() {\n  let x = 1u64x\n}\n");
}

#[test]
fn legacy_nominal_u64_int_comparison_behavior_preserved() {
    // Legacy ABI v0 nominal-U64 typed path (no U64 literal) remains accepted as before.
    // No ABI version gating exists yet; this preserves old behavior without enabling U64 literals.
    let ok = compile_to_wat(
        "fn main() {\n  let a: u64 = 1\n  let b: int = 2\n  if a < b { println(1) }\n  if a == b { println(0) }\n}\n",
        Some("legacy.ax"),
    );
    assert!(ok.is_ok(), "{ok:?}");
}

#[test]
fn u64_literal_path_still_blocked_with_stable_diagnostic() {
    let e = errs("fn main() {\n  let x: u64 = 1u64\n}\n");
    assert!(
        e.iter()
            .any(|d| d.code == "AX-TYP-0202"
                && d.stage == astrixa::error::DiagnosticStage::TypeChecking),
        "{e:?}"
    );
}
