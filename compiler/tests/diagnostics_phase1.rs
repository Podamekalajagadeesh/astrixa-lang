//! Phase 1 diagnostics conformance: stable identities, positions, grouping.

use astrixa::ast::{Pos, StmtKind};
use astrixa::error::group_by_message;
use astrixa::lexer::Lexer;
use astrixa::parser::Parser;
use astrixa::pipeline::{compile_to_wat, CompileError_};
use std::fs;

fn type_errors(source: &str) -> Vec<astrixa::error::CompileError> {
    match compile_to_wat(source, Some("diag.ax")).expect_err("should fail") {
        CompileError_::Type(errors) => errors,
        CompileError_::Parse(err) => panic!("expected type errors, got parse: {err}"),
        CompileError_::Lowering(err) => panic!("expected type errors, got lowering: {err}"),
        CompileError_::Codegen(err) => panic!("expected type errors, got codegen: {err}"),
    }
}

fn parse_error(source: &str) -> astrixa::error::CompileError {
    match compile_to_wat(source, Some("diag.ax")).expect_err("should fail") {
        CompileError_::Parse(err) => err,
        CompileError_::Type(errors) => panic!("expected parse error, got: {errors:?}"),
        CompileError_::Lowering(err) => panic!("expected parse error, got lowering: {err:?}"),
        CompileError_::Codegen(err) => panic!("expected parse error, got codegen: {err:?}"),
    }
}

#[test]
fn parser_errors_and_spans_use_precise_positions() {
    let err = parse_error("fn main {\n  let x = @\n}\n");
    assert_eq!((err.line, err.column), (2, 11));
    assert!(err.code.starts_with("AX-SYN-"));
    assert_eq!(err.file.as_deref(), Some("diag.ax"));
    assert!(err.to_string().contains("diag.ax:2:11"));

    let import_error = parse_error("import @\n");
    assert_eq!((import_error.line, import_error.column), (1, 8));

    let missing_paren = parse_error("fn main {\n  let x = (1\n}\n");
    assert_eq!((missing_paren.line, missing_paren.column), (3, 1));
    assert!(missing_paren
        .message
        .contains("Expected ')' to close parenthesized expression"));

    let mut parser = Parser::new(
        Lexer::new("fn main {\n  let value = (42)\n}\n"),
        Some("span.ax".into()),
    );
    let statements = parser.parse().expect("well-formed source should parse");
    let StmtKind::Function { body, .. } = &statements[0].kind else {
        panic!("expected a function");
    };
    let StmtKind::Let { value, .. } = &body[0].kind else {
        panic!("expected a let statement");
    };
    assert_eq!(
        value.span.start,
        Pos {
            line: 2,
            column: 15
        }
    );
    assert_eq!(
        value.span.end,
        Pos {
            line: 2,
            column: 19
        }
    );
    assert_eq!(
        body[0].span.end,
        Pos {
            line: 2,
            column: 19
        }
    );
    assert_eq!(statements[0].span.end, Pos { line: 3, column: 2 });
}

#[test]
fn undefined_variable_reports_use_site_position() {
    let errs = type_errors("fn main {\n  println(missing)\n}\n");
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].line, 2);
    assert!(errs[0].column > 0);
    assert!(
        errs[0].message.contains("missing")
            || errs[0].message.to_lowercase().contains("not defined")
    );
}

#[test]
fn invalid_assignment_reports_assignment_position() {
    let errs = type_errors("fn main {\n  let x = 1\n  x = \"hi\"\n}\n");
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].line, 3);
    assert!(errs[0].message.contains("cannot assign"));
}

#[test]
fn invalid_argument_type_reports_argument_position() {
    let errs = type_errors(
        "fn add(a: Int, b: Int) -> Int { return a + b }\nfn main {\n  add(1, \"hi\")\n}\n",
    );
    assert!(errs
        .iter()
        .any(|e| e.line == 3 && e.message.contains("argument")));
}

#[test]
fn invalid_return_type_reports_return_position() {
    let errs = type_errors("fn f() -> Int {\n  return \"hi\"\n}\nfn main { f() }\n");
    assert!(errs.iter().any(|e| e.line == 2
        && (e.message.contains("declared to return") || e.message.contains("returns"))));
}

#[test]
fn import_resolution_error_reports_import_position() {
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "astrixa_diag_phase1_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.ax");
    fs::write(&main, "import missing\nfn main { }\n").unwrap();
    let src = fs::read_to_string(&main).unwrap();
    let err = match astrixa::pipeline::compile_to_wat(&src, Some(main.to_str().unwrap())) {
        Err(CompileError_::Parse(e)) => e,
        Err(CompileError_::Lowering(e)) => e,
        Err(CompileError_::Codegen(e)) => e,
        Err(CompileError_::Type(es)) => es[0].clone(),
        Ok(_) => panic!("expected import error"),
    };
    let _ = fs::remove_file(&main);
    let _ = fs::remove_dir(&dir);
    assert_eq!(err.line, 1);
    assert!(
        err.message.contains("Module 'missing' not found")
            || err.message.to_lowercase().contains("import")
    );
    assert!(err.code.starts_with("AX-IMP-"));
}

#[test]
fn identical_messages_at_different_files_do_not_collapse() {
    let e1 = astrixa::error::CompileError::type_error("same", Some("a.ax".into()), 2, 1);
    let e2 = astrixa::error::CompileError::type_error("same", Some("b.ax".into()), 2, 1);
    let groups = group_by_message(&[e1, e2]);
    assert_eq!(groups.len(), 2);
}

#[test]
fn identical_messages_same_file_different_locations_do_not_collapse() {
    let e1 = astrixa::error::CompileError::type_error("same", Some("a.ax".into()), 2, 1);
    let e2 = astrixa::error::CompileError::type_error("same", Some("a.ax".into()), 5, 1);
    let groups = group_by_message(&[e1, e2]);
    assert_eq!(groups.len(), 2);
}

#[test]
fn synthetic_diagnostic_has_no_fake_source_line() {
    let e =
        astrixa::error::CompileError::new(astrixa::error::ErrorKind::Other, "internal", None, 0, 0);
    assert!(e.is_synthetic());
    let s = e.to_string();
    assert!(!s.contains("line 0"));
    assert!(s.contains("internal"));
}
