use wasmi::{Engine, Extern, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

fn instantiate(source: &str, memory_limit: usize) -> (Store<StoreLimits>, wasmi::Instance) {
    let wat = astrixa::pipeline::compile_to_wat(source, None)
        .unwrap_or_else(|error| panic!("compilation failed: {error}\n--- source ---\n{source}"));
    let wasm = wat::parse_str(&wat)
        .unwrap_or_else(|error| panic!("generated WAT failed to encode: {error}\n{wat}"));
    let engine = Engine::default();
    let module = Module::new(&engine, &wasm[..]).expect("module should compile");
    let limits = StoreLimitsBuilder::new().memory_size(memory_limit).build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|limits| limits);
    let mut linker = Linker::<StoreLimits>::new(&engine);
    linker
        .func_wrap("env", "gas_charge", |_amount: i32| {})
        .expect("gas_charge test import should be accepted");
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .expect("module should instantiate");

    (store, instance)
}

#[test]
fn concatenation_traps_on_out_of_bounds_and_unterminated_string_pointers() {
    let source = r#"
        fn concatenate(left: string, right: string) -> string {
            return left + right
        }
        fn main {}
    "#;
    let (mut store, instance) = instantiate(source, 65_536);
    let concatenate = instance
        .get_typed_func::<(i32, i32), i32>(&store, "concatenate")
        .expect("concatenate should be exported");
    let memory = match instance.get_export(&store, "memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module should export memory"),
    };
    let memory_len = memory.data(&store).len();
    assert_eq!(memory_len, 65_536);

    assert!(
        concatenate
            .call(&mut store, (memory_len as i32, 0))
            .is_err(),
        "a pointer at the first byte past memory must trap"
    );

    memory.data_mut(&mut store)[memory_len - 1] = b'x';
    assert!(
        concatenate
            .call(&mut store, ((memory_len - 1) as i32, 0))
            .is_err(),
        "a string without a terminator before memory ends must trap"
    );
}

#[test]
fn concatenation_traps_when_memory_growth_is_denied() {
    let left = "a".repeat(32_000);
    let right = "b".repeat(32_000);
    let source = format!("fn main {{\n  let joined = \"{left}\" + \"{right}\"\n}}\n");
    let (mut store, instance) = instantiate(&source, 65_536);
    let memory = match instance.get_export(&store, "memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("module should export memory"),
    };
    assert_eq!(
        memory.data(&store).len(),
        65_536,
        "the literals should fit in the initial page"
    );

    let main = instance
        .get_typed_func::<(), i32>(&store, "main")
        .expect("main should be exported");
    assert!(
        main.call(&mut store, ()).is_err(),
        "concat allocation beyond the configured memory limit must trap"
    );
}
