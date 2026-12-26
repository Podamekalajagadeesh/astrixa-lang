//! Signed i32 arithmetic semantics (wrapping) and const-fold/runtime parity.

use astrixa::codegen::wasm::generate_wasm_module;
use astrixa::lexer::Lexer;
use astrixa::lowering::lower_with_types;
use astrixa::opt::optimize_module;
use astrixa::parser::Parser;
use astrixa::typechecker::TypeChecker;
use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

fn compile_modes(source: &str) -> (String, String) {
    let lexer = Lexer::new(source);
    let mut parser = Parser::new(lexer, Some("int_sem.ax".to_string()));
    let ast = parser.parse().expect("parse");
    let mut checker = TypeChecker::new(Some("int_sem.ax".to_string()));
    checker.check(&ast).expect("typecheck");
    let ir = lower_with_types(&ast, checker.type_env()).expect("lower");
    let unopt = generate_wasm_module(&ir);
    let opt_ir = optimize_module(&ir);
    let opt = generate_wasm_module(&opt_ir);
    (unopt, opt)
}

struct Host {
    out: String,
}
fn decode_c_string(caller: &Caller<'_, Host>, ptr: i32) -> String {
    let memory = match caller.get_export("memory") {
        Some(Extern::Memory(m)) => m,
        _ => panic!("no memory"),
    };
    let bytes = memory.data(caller);
    let start = (ptr as usize).min(bytes.len());
    let end = bytes[start..]
        .iter()
        .position(|b| *b == 0)
        .map(|o| start + o)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}
fn run_wat(wat: &str) -> Result<String, String> {
    let wasm = wat::parse_str(wat).map_err(|e| format!("wat encode: {e}"))?;
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
        .validate_all(&wasm)
        .map_err(|e| format!("invalid wasm: {e}"))?;
    let engine = Engine::default();
    let module = Module::new(&engine, &wasm).map_err(|e| format!("module: {e}"))?;
    let mut store = Store::new(&engine, Host { out: String::new() });
    let mut linker = <Linker<Host>>::new(&engine);
    linker
        .func_wrap("env", "print_int", |mut c: Caller<'_, Host>, v: i32| {
            c.data_mut().out.push_str(&v.to_string());
        })
        .unwrap();
    linker
        .func_wrap("env", "println_int", |mut c: Caller<'_, Host>, v: i32| {
            c.data_mut().out.push_str(&v.to_string());
            c.data_mut().out.push('\n');
        })
        .unwrap();
    linker
        .func_wrap("env", "print_i64", |mut c: Caller<'_, Host>, v: i64| {
            c.data_mut().out.push_str(&v.to_string());
        })
        .unwrap();
    linker
        .func_wrap("env", "println_i64", |mut c: Caller<'_, Host>, v: i64| {
            c.data_mut().out.push_str(&v.to_string());
            c.data_mut().out.push('\n');
        })
        .unwrap();
    linker
        .func_wrap("env", "print_bool", |mut c: Caller<'_, Host>, v: i32| {
            c.data_mut()
                .out
                .push_str(if v != 0 { "true" } else { "false" });
        })
        .unwrap();
    linker
        .func_wrap("env", "println_bool", |mut c: Caller<'_, Host>, v: i32| {
            c.data_mut()
                .out
                .push_str(if v != 0 { "true" } else { "false" });
            c.data_mut().out.push('\n');
        })
        .unwrap();
    linker
        .func_wrap("env", "print_str", |mut c: Caller<'_, Host>, p: i32| {
            let t = decode_c_string(&c, p);
            c.data_mut().out.push_str(&t);
        })
        .unwrap();
    linker
        .func_wrap("env", "println_str", |mut c: Caller<'_, Host>, p: i32| {
            let t = decode_c_string(&c, p);
            c.data_mut().out.push_str(&t);
            c.data_mut().out.push('\n');
        })
        .unwrap();
    // fallback no-ops for unexpected imports
    for name in ["print", "println", "len", "panic"] {
        let _ = linker.func_wrap("env", name, |_: Caller<'_, Host>| {});
    }
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .map_err(|e| format!("instantiate: {e}"))?;
    let main = instance
        .get_typed_func::<(), i32>(&store, "main")
        .map_err(|e| format!("get main: {e}"))?;
    main.call(&mut store, ())
        .map_err(|e| format!("trap: {e}"))?;
    Ok(store.data().out.clone())
}

fn assert_case(source: &str, expected: &str) {
    let (unopt, opt) = compile_modes(source);
    let u = run_wat(&unopt).unwrap_or_else(|e| panic!("unopt failed: {e}\n{unopt}"));
    let o = run_wat(&opt).unwrap_or_else(|e| panic!("opt failed: {e}\n{opt}"));
    assert_eq!(u, expected, "unoptimized mismatch\n{unopt}");
    assert_eq!(o, expected, "optimized mismatch\n{opt}");
}

fn assert_trap(source: &str, needle: &str) {
    let (unopt, opt) = compile_modes(source);
    let u = run_wat(&unopt).expect_err("unopt should trap");
    let o = run_wat(&opt).expect_err("opt should trap");
    assert!(
        u.contains(needle)
            || u.to_lowercase().contains("trap")
            || u.to_lowercase().contains("unreachable"),
        "unopt trap mismatch: {u}"
    );
    assert!(
        o.contains(needle)
            || o.to_lowercase().contains("trap")
            || o.to_lowercase().contains("unreachable"),
        "opt trap mismatch: {o}"
    );
    // also ensure opt didn't fold the trapping op into a constant return (it would have run ok)
}

fn main_print(expr: &str) -> String {
    format!("fn main() {{\n    print({expr})\n}}\n")
}

#[test]
fn wrapping_add_sub_mul_neg() {
    assert_case(&main_print("2147483647 + 1"), "-2147483648");
    assert_case(&main_print("2147483647 - (0 - 1)"), "-2147483648"); // 2147483647 - (-1)
    assert_case(&main_print("1073741824 * 2"), "-2147483648");
    assert_case(&main_print("-2147483648 - 1"), "2147483647");
    assert_case(&main_print("-(-2147483648)"), "-2147483648");
    assert_case(&main_print("-(-2147483648 + 0)"), "-2147483648");
}

#[test]
fn div_rem_edges() {
    assert_trap(&main_print("1 / 0"), "integer division by zero");
    assert_trap(&main_print("-2147483648 / -1"), "integer overflow");
    assert_case(&main_print("-2147483648 % -1"), "0");
    assert_case(&main_print("-5 / 2"), "-2");
    assert_case(&main_print("-5 % 2"), "-1");
}

#[test]
fn non_folded_runtime_matches() {
    // variables prevent const folding; confirms runtime/WASM behavior
    let src = r#"
fn main() {
    let a = 2147483647
    let b = 1
    print(a + b)
}
"#;
    assert_case(src, "-2147483648");
    let src2 = r#"
fn main() {
    let a = 0 - 2147483647 - 1
    let b = 0 - 1
    print(a / b)
}
"#;
    assert_trap(src2, "overflow");
    let src3 = r#"
fn main() {
    let a = 0 - 2147483647 - 1
    let b = 0 - 1
    print(a % b)
}
"#;
    assert_case(src3, "0");
}

#[test]
fn optimized_binary_still_valid_for_overflowing_constant() {
    // used to emit invalid WAT literal i32.const -2147483649
    let (unopt, opt) = compile_modes(&main_print("-2147483648 - 1"));
    let o = run_wat(&opt).expect("optimized should be valid and run");
    let u = run_wat(&unopt).expect("unoptimized should run");
    assert_eq!(o, "2147483647");
    assert_eq!(u, "2147483647");
    assert!(
        opt.contains("i32.const 2147483647"),
        "should fold to valid i32 result"
    );
    assert!(!opt.contains("i32.const -2147483649"));
    assert!(!opt.contains("i32.const 2147483648")); // no out-of-range magnitude literal left behind
}
