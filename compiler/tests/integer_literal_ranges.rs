use astrixa::pipeline::{compile_to_wat, CompileError_};

fn type_errors(src: &str) -> Vec<astrixa::error::CompileError> {
    match compile_to_wat(src, Some("range.ax")).expect_err("expected type error") {
        CompileError_::Type(errors) => errors,
        CompileError_::Parse(e) => panic!("expected type errors, got parse error: {e}"),
        CompileError_::Lowering(e) => panic!("expected type errors, got lowering error: {e}"),
        CompileError_::Codegen(e) => panic!("expected type errors, got codegen error: {e}"),
    }
}

fn ok(src: &str) {
    compile_to_wat(src, Some("range.ax")).unwrap_or_else(|e| panic!("expected success, got: {e}"));
}

#[test]
fn accepts_i32_min_max_and_zero() {
    ok("fn main {\n  let a = 0\n  let b = 42\n  let c = 2147483647\n  let d = -2147483648\n  println(a + b + c + d)\n}\n");
}

#[test]
fn accepts_negative_literals_and_unary_negation() {
    ok("fn main {\n  let a = -42\n  let b = -1\n  let c = 10\n  let d = -c\n  println(a + b + d)\n}\n");
}

#[test]
fn rejects_positive_literal_above_i32_max() {
    let errs = type_errors("fn main {\n  let x = 2147483648\n  println(x)\n}\n");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("outside supported Int range")),
        "{errs:?}"
    );
    let e = errs
        .iter()
        .find(|e| e.message.contains("outside supported Int range"))
        .unwrap();
    assert_eq!(e.line, 2);
    assert!(e.column > 0);
    assert_eq!(e.code, "AX-TYP-0001");
    assert_eq!(e.stage, astrixa::error::DiagnosticStage::TypeChecking);
}

#[test]
fn rejects_negative_literal_below_i32_min() {
    // magnitude is 2147483649, one beyond i32::MIN magnitude edge case
    let errs = type_errors("fn main {\n  let x = -2147483649\n  println(x)\n}\n");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("outside supported Int range")),
        "{errs:?}"
    );
    let e = errs
        .iter()
        .find(|e| e.message.contains("outside supported Int range"))
        .unwrap();
    assert_eq!(e.line, 2);
}

#[test]
fn rejects_large_hex_literal_out_of_range() {
    let errs = type_errors("fn main {\n  let x = 0x80000000\n  println(x)\n}\n");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("outside supported Int range")),
        "{errs:?}"
    );
}

#[test]
fn accepts_hex_literal_in_range_and_i32_min_via_negation() {
    ok("fn main {\n  let a = 0x7fffffff\n  let b = -0x80000000\n  println(a + b)\n}\n");
}

#[test]
fn ordinary_integer_expressions_still_work() {
    ok("fn main {\n  let x = 10\n  let y = 20\n  let z = x * y - 5\n  if z > 0 {\n    println(z)\n  }\n}\n");
}

#[test]
fn accepts_wrapping_negation_of_i32_min() {
    // Int arithmetic is wrapping i32: -(-2147483648) == -2147483648.
    ok("fn main {\n  let x = -(-2147483648)\n  let y = -(-2147483648 + 0)\n  println(x)\n  println(y)\n}\n");
}

#[test]
fn accepts_parenthesized_i32_min_and_double_negation_of_non_min() {
    ok("fn main {\n  let a = (-2147483648)\n  let b = -(-2147483647)\n  let c = -(-1)\n  println(a + b + c)\n}\n");
}
