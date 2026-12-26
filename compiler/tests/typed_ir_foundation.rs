use astrixa::abi::CompileOptions;
use astrixa::codegen::wasm::{generate_wasm_module, generate_wasm_module_with_options_result};
use astrixa::ir::{IRFunction, IRInstr, IRModule, IRValueType};
use astrixa::lexer::Lexer;
use astrixa::lowering::lower_with_types;
use astrixa::opt::{const_fold, optimize_module};
use astrixa::parser::Parser;
use astrixa::typechecker::TypeChecker;

fn parse_and_check(src: &str) -> (Vec<astrixa::ast::Stmt>, astrixa::typechecker::TypeEnv) {
    let lexer = Lexer::new(src);
    let mut parser = Parser::new(lexer, Some("test.ax".to_string()));
    let ast = parser.parse().expect("parse");
    let mut checker = TypeChecker::new(Some("test.ax".to_string()));
    checker.check(&ast).expect("typecheck");
    (ast, checker.type_env())
}

fn lower_src(src: &str) -> IRModule {
    let (ast, env) = parse_and_check(src);
    lower_with_types(&ast, env).expect("lower")
}

#[test]
fn existing_i32_function_metadata_defaults() {
    let m = lower_src("fn main() {\n  let x = 1\n  println(x)\n}\n");
    let main = m.find_function("main").expect("main");
    assert_eq!(main.param_types, vec![]);
    assert_eq!(main.result_type, IRValueType::I32);
    assert!(main.local_types.iter().all(|t| *t == IRValueType::I32));
    assert_eq!(main.local_count, main.local_types.len());
}

#[test]
fn params_results_and_local_slot_types_are_retained() {
    let m = lower_src("fn add(a: int, b: int) -> int {\n  let c = a\n  return c\n}\nfn main() { println(add(1,2)) }\n");
    let add = m.find_function("add").expect("add");
    assert_eq!(add.param_count, 2);
    assert_eq!(add.param_types, vec![IRValueType::I32, IRValueType::I32]);
    assert_eq!(add.result_type, IRValueType::I32);
    // params + local c + maybe no scratch
    assert_eq!(add.local_types[0], IRValueType::I32);
    assert_eq!(add.local_types[1], IRValueType::I32);
    assert_eq!(add.local_types[2], IRValueType::I32);
    assert_eq!(add.local_count, add.local_types.len());
}

#[test]
fn scratch_slots_remain_i32_for_array_ops() {
    let m = lower_src("fn main() {\n  let a = [1,2]\n  println(a[0])\n}\n");
    let main = m.find_function("main").expect("main");
    assert!(main.local_count >= 6); // a + 5 scratch
    assert_eq!(main.local_types.len(), main.local_count);
    // last 5 are scratch and must be i32
    let n = main.local_types.len();
    for t in &main.local_types[n - 5..n] {
        assert_eq!(*t, IRValueType::I32);
    }
}

#[test]
fn mixed_i32_i64_slot_layout_is_representable_at_ir_level() {
    let mut f = IRFunction::new("mix".to_string());
    f.param_count = 2;
    f.param_types = vec![IRValueType::I32, IRValueType::I64];
    f.result_type = IRValueType::I64;
    f.local_types = vec![
        IRValueType::I32,
        IRValueType::I64,
        IRValueType::I32,
        IRValueType::I64,
    ];
    f.local_count = f.local_types.len();
    f.instructions = vec![IRInstr::LoadConstInt(0), IRInstr::Return];
    let m = IRModule {
        functions: vec![f.clone()],
    };
    assert_eq!(m.functions[0].param_types[1], IRValueType::I64);
    assert_eq!(m.functions[0].local_types[3], IRValueType::I64);
    // V0 codegen must reject i64 typed executable function (structured), not emit.
    let err = generate_wasm_module_with_options_result(&m, CompileOptions::v0())
        .expect_err("i64 should be rejected");
    assert_eq!(err.code, "AX-CG-0201");
    assert!(err.message.contains("requires explicit ABI v1 target"));
}

#[test]
fn u64_annotated_signature_codegen_rejected_on_v0() {
    // U64 type annotation is representable in metadata; V0 codegen remains blocked.
    let m = lower_src(
        "fn f(a: int, b: u64) {\n  let c = a\n  println(c)\n}\nfn main() { println(1) }\n",
    );
    let f = m.find_function("f").expect("f");
    assert_eq!(f.param_types, vec![IRValueType::I32, IRValueType::I64]);
    assert_eq!(f.local_types[0], IRValueType::I32);
    assert_eq!(f.local_types[1], IRValueType::I64);
    assert_eq!(f.local_types[2], IRValueType::I32); // c
    let err = generate_wasm_module_with_options_result(&m, CompileOptions::v0())
        .expect_err("i64 metadata should block codegen on v0");
    assert_eq!(err.code, "AX-CG-0201");
}

#[test]
fn inlining_preserves_i32_slot_type_metadata() {
    let module = IRModule {
        functions: vec![
            IRFunction {
                name: "add".to_string(),
                param_count: 2,
                instructions: vec![
                    IRInstr::LoadLocal(0),
                    IRInstr::LoadLocal(1),
                    IRInstr::Add,
                    IRInstr::Return,
                ],
                local_count: 2,
                param_types: vec![IRValueType::I32; 2],
                result_type: IRValueType::I32,
                local_types: vec![IRValueType::I32; 2],
            },
            IRFunction {
                name: "main".to_string(),
                param_count: 0,
                instructions: vec![
                    IRInstr::LoadConstInt(2),
                    IRInstr::LoadConstInt(3),
                    IRInstr::Call {
                        name: "add".to_string(),
                        param_types: vec![IRValueType::I32, IRValueType::I32],
                        arg_types: vec![IRValueType::I32, IRValueType::I32],
                        result_type: IRValueType::I32,
                    },
                    IRInstr::Return,
                ],
                local_count: 0,
                param_types: vec![],
                result_type: IRValueType::I32,
                local_types: vec![],
            },
        ],
    };
    let optimized = optimize_module(&module);
    let main = optimized.find_function("main").expect("main");
    assert!(main
        .instructions
        .iter()
        .all(|i| !matches!(i, IRInstr::Call { name, .. } if name == "add")));
    assert_eq!(main.local_count, 2);
    assert_eq!(main.local_types, vec![IRValueType::I32, IRValueType::I32]);
}

#[test]
fn inlining_refuses_non_i32_typed_candidate() {
    let module = IRModule {
        functions: vec![
            IRFunction {
                name: "id".to_string(),
                param_count: 1,
                instructions: vec![IRInstr::LoadLocal(0), IRInstr::Return],
                local_count: 1,
                param_types: vec![IRValueType::I64],
                result_type: IRValueType::I64,
                local_types: vec![IRValueType::I64],
            },
            IRFunction {
                name: "main".to_string(),
                param_count: 0,
                instructions: vec![
                    IRInstr::LoadConstInt(0),
                    IRInstr::Call {
                        name: "id".to_string(),
                        param_types: vec![IRValueType::I64],
                        arg_types: vec![IRValueType::I64],
                        result_type: IRValueType::I64,
                    },
                    IRInstr::Return,
                ],
                local_count: 0,
                param_types: vec![],
                result_type: IRValueType::I32,
                local_types: vec![],
            },
        ],
    };
    let optimized = optimize_module(&module);
    let main = optimized.find_function("main").expect("main");
    assert!(main
        .instructions
        .iter()
        .any(|i| matches!(i, IRInstr::Call { name, .. } if name == "id")));
}

#[test]
fn const_fold_preserves_typed_metadata_and_does_not_touch_non_i32_layouts() {
    let mut f = IRFunction {
        name: "f".to_string(),
        param_count: 1,
        instructions: vec![
            IRInstr::LoadConstInt(1),
            IRInstr::LoadConstInt(2),
            IRInstr::Add,
            IRInstr::Return,
        ],
        local_count: 2,
        param_types: vec![IRValueType::I64],
        result_type: IRValueType::I64,
        local_types: vec![IRValueType::I64, IRValueType::I32],
    };
    const_fold(&mut f.instructions);
    assert_eq!(f.instructions[0], IRInstr::LoadConstInt(3));
    assert_eq!(f.param_types, vec![IRValueType::I64]);
    assert_eq!(f.result_type, IRValueType::I64);
    assert_eq!(f.local_types, vec![IRValueType::I64, IRValueType::I32]);
}

#[test]
fn existing_v0_output_unchanged_for_simple_program() {
    let src = "fn main() {\n  let x = 1\n  println(x)\n}\n";
    let (ast, env) = parse_and_check(src);
    let ir = lower_with_types(&ast, env).expect("lower");
    let wat = generate_wasm_module(&ir);
    assert!(wat.contains("(func $main"));
    assert!(!wat.contains("(func $main (param"));
    assert!(!wat.contains("(func $__alloc (param i64)")); // allocator stays i32
    assert!(wat.contains("(result i32)"));
    assert!(wat.contains("i32.const 1"));
    assert!(!wat.contains("i64"));
}
