use astrixa::abi::CompileOptions;
use astrixa::codegen::wasm::generate_wasm_module_with_options_result;
use astrixa::ir::{IRFunction, IRInstr, IRModule, IRValueType};
use astrixa::lexer::Lexer;
use astrixa::lowering::lower_with_types;
use astrixa::parser::Parser;
use astrixa::typechecker::TypeChecker;

fn parse_and_lower(src: &str) -> IRModule {
    let lexer = Lexer::new(src);
    let mut parser = Parser::new(lexer, Some("test.ax".to_string()));
    let ast = parser.parse().expect("parse");
    let mut checker = TypeChecker::new(Some("test.ax".to_string()));
    checker.check(&ast).expect("typecheck");
    lower_with_types(&ast, checker.type_env()).expect("lower")
}

#[test]
fn internal_i32_call_carries_resolved_signature_metadata() {
    let m = parse_and_lower(
        "fn add(a: int, b: int) -> int { return a }\nfn main() { println(add(1,2)) }\n",
    );
    let main = m.find_function("main").expect("main");
    let call = main
        .instructions
        .iter()
        .find_map(|i| match i {
            IRInstr::Call {
                name,
                param_types,
                arg_types,
                result_type,
            } if name == "add" => Some((param_types.clone(), arg_types.clone(), *result_type)),
            _ => None,
        })
        .expect("typed call");
    assert_eq!(call.0, vec![IRValueType::I32, IRValueType::I32]);
    assert_eq!(call.1, vec![IRValueType::I32, IRValueType::I32]);
    assert_eq!(call.2, IRValueType::I32);
}

#[test]
fn existing_i32_call_codegen_still_works() {
    let m = parse_and_lower("fn id(x: int) -> int { return x }\nfn main() { println(id(7)) }\n");
    let wat = generate_wasm_module_with_options_result(&m, CompileOptions::v0()).expect("codegen");
    assert!(wat.contains("call $id"));
    assert!(!wat.contains("AX-CG-0201"));
}

#[test]
fn codegen_rejects_i64_typed_call_metadata_on_v0_but_allows_v1() {
    let m = IRModule {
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
                instructions: vec![IRInstr::LoadConstInt(0), IRInstr::Return],
                local_count: 0,
                param_types: vec![],
                result_type: IRValueType::I32,
                local_types: vec![],
            },
        ],
    };
    let err = generate_wasm_module_with_options_result(&m, CompileOptions::v0())
        .expect_err("must reject on v0");
    assert_eq!(err.code, "AX-CG-0201");
    let wat = generate_wasm_module_with_options_result(
        &m,
        CompileOptions::with_abi_target(astrixa::abi::AbiTarget::V1),
    )
    .expect("v1 should accept typed i64 signature");
    assert!(wat.contains("(param i64) (result i64)"));
}

#[test]
fn codegen_rejects_mismatched_call_metadata() {
    let m = IRModule {
        functions: vec![
            IRFunction {
                name: "id".to_string(),
                param_count: 1,
                instructions: vec![IRInstr::LoadLocal(0), IRInstr::Return],
                local_count: 1,
                param_types: vec![IRValueType::I32],
                result_type: IRValueType::I32,
                local_types: vec![IRValueType::I32],
            },
            IRFunction {
                name: "main".to_string(),
                param_count: 0,
                instructions: vec![
                    IRInstr::LoadConstInt(0),
                    IRInstr::Call {
                        name: "id".to_string(),
                        param_types: vec![IRValueType::I32],
                        arg_types: vec![IRValueType::I64],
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
    let err = generate_wasm_module_with_options_result(&m, CompileOptions::v0())
        .expect_err("must reject");
    assert_eq!(err.code, "AX-CG-0300");
}

#[test]
fn imported_module_function_call_preserves_resolved_metadata() {
    let src = "import math\nfn main() { println(math.add(1,2)) }\n";
    let lexer = Lexer::new(src);
    let mut parser = Parser::new(lexer, Some("importer.ax".to_string()));
    let ast = parser.parse().expect("parse");
    let mut loader = astrixa::loader::ModuleLoader::new();
    loader.add_search_path(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../stdlib"));
    let imports = loader.resolve_imports(&ast).expect("imports");
    let ast = astrixa::loader::qualify_imported_calls(&ast, &imports).expect("qualify");
    let mut program = imports.functions.clone();
    program.extend(ast.iter().cloned());
    let mut checker = TypeChecker::new(Some("importer.ax".to_string()));
    checker.set_private_imports(imports.private);
    checker.check(&program).expect("check");
    let ir = lower_with_types(&program, checker.type_env()).expect("lower");
    let main = ir.find_function("main").expect("main");
    let has_typed = main.instructions.iter().any(|i| matches!(i, IRInstr::Call { name, param_types, arg_types, result_type }
        if name == "math.add" && param_types == &vec![IRValueType::I32, IRValueType::I32] && arg_types == &vec![IRValueType::I32, IRValueType::I32] && *result_type == IRValueType::I32));
    assert!(has_typed);
}
