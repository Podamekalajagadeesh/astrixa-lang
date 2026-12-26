use astrixa::ast::{Expr, ExprKind, Param, Span, Stmt, StmtKind};
use astrixa::error::{DiagnosticStage, ErrorKind};
use astrixa::lowering::lower_with_types;
use astrixa::pipeline::{compile_to_wat, CompileError_};
use astrixa::types::Type;
use std::collections::HashMap;

fn u64_lit() -> Expr {
    Expr::new(ExprKind::U64(1), Span::default())
}

#[test]
fn lowering_stage_u64_error_survives_pipeline_style_variant_with_original_fields() {
    // Bypass typechecker: construct AST with U64 node and lower directly.
    let stmts = vec![Stmt::new(
        StmtKind::Function {
            name: "main".to_string(),
            params: vec![],
            return_type: None,
            body: vec![Stmt::new(
                StmtKind::Let {
                    name: "x".to_string(),
                    ty: None,
                    value: u64_lit(),
                },
                Span::default(),
            )],
            exported: false,
        },
        Span::default(),
    )];

    let err = lower_with_types(&stmts, Default::default()).expect_err("lowering should fail");
    assert_eq!(err.kind, ErrorKind::TypeError);
    assert_eq!(err.code, "AX-TYP-0202");
    assert_eq!(err.stage, DiagnosticStage::Lowering);
    assert!(err
        .message
        .contains("U64 lowering requires ABI v1 execution support"));
    assert!(err
        .help
        .as_deref()
        .unwrap_or("")
        .contains("current i32 backend"));

    // Pipeline mapping preserves the original CompileError unchanged.
    let wrapped = CompileError_::Lowering(err.clone());
    match wrapped {
        CompileError_::Lowering(inner) => {
            assert_eq!(inner.kind, err.kind);
            assert_eq!(inner.code, err.code);
            assert_eq!(inner.stage, err.stage);
            assert_eq!(inner.message, err.message);
            assert_eq!(inner.help, err.help);
            assert_eq!(inner.line, err.line);
            assert_eq!(inner.column, err.column);
        }
        other => panic!("expected Lowering variant, got: {other:?}"),
    }
}

#[test]
fn genuine_parser_errors_remain_parse_variant() {
    let e = compile_to_wat("fn main { let x = }", Some("bad.ax")).unwrap_err();
    match e {
        CompileError_::Parse(inner) => {
            assert_eq!(inner.stage, DiagnosticStage::Parser);
            assert!(inner.code.starts_with("AX-SYN-"));
        }
        other => panic!("expected Parse, got: {other:?}"),
    }
}

#[test]
fn text_comparison_lowering_propagates_failures_without_fallback() {
    // Applicable text comparison (both sides typed as String) where left arg lowering fails.
    // Must propagate structured lowering error, not swallow/fallback/re-lower.
    let mut types = astrixa::typechecker::TypeEnv::default();
    let mut main_scope = HashMap::new();
    main_scope.insert("s".to_string(), Type::String);
    types.scopes.insert("main".to_string(), main_scope);
    types.function_returns.insert("f".to_string(), Type::String);

    let left = Expr::new(
        ExprKind::Call("f".to_string(), vec![u64_lit()]),
        Span::default(),
    );
    let right = Expr::new(ExprKind::String("x".to_string()), Span::default());
    let cmp = Expr::new(
        ExprKind::Eq(Box::new(left), Box::new(right)),
        Span::default(),
    );

    let stmts = vec![
        Stmt::new(
            StmtKind::Function {
                name: "f".to_string(),
                params: vec![Param {
                    name: "a".to_string(),
                    ty: Some(Type::Int),
                }],
                return_type: Some(Type::String),
                body: vec![Stmt::new(
                    StmtKind::Return(Some(Expr::new(
                        ExprKind::String("ok".to_string()),
                        Span::default(),
                    ))),
                    Span::default(),
                )],
                exported: false,
            },
            Span::default(),
        ),
        Stmt::new(
            StmtKind::Function {
                name: "main".to_string(),
                params: vec![],
                return_type: None,
                body: vec![Stmt::new(StmtKind::Expression(cmp), Span::default())],
                exported: false,
            },
            Span::default(),
        ),
    ];

    let err = lower_with_types(&stmts, types).expect_err("must propagate lowering error");
    assert_eq!(err.code, "AX-TYP-0202");
    assert_eq!(err.stage, DiagnosticStage::Lowering);
    assert_eq!(err.kind, ErrorKind::TypeError);
}

#[test]
fn existing_successful_string_equality_and_inequality_lowering_unchanged() {
    let src = r#"
fn main() {
    let a = "hi"
    let b = "hi"
    let c = "bye"
    if a == b { print("eq") }
    if a != c { print("ne") }
}
"#;
    let wat = compile_to_wat(src, Some("cmp.ax")).expect("should compile");
    assert!(wat.contains("(module"));
    assert!(wat.contains("string_eq"));
}

#[test]
fn cli_prints_diagnostic_and_exits_nonzero() {
    let exe = env!("CARGO_BIN_EXE_astrixa");
    let dir = std::env::temp_dir();
    let path = dir.join(format!(
        "astrixa_bad_{}_{}.ax",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, "fn main { let x = }\n").unwrap();
    let out = std::process::Command::new(exe)
        .arg(&path)
        .output()
        .expect("run cli");
    let _ = std::fs::remove_file(&path);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let combined = format!("{stderr}\n{stdout}");
    assert!(
        combined.contains("SyntaxError")
            || combined.contains("AX-SYN-")
            || combined.contains("error"),
        "{combined}"
    );
}
