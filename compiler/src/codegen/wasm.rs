//! ASTRIXA WASM Code Generator
//!
//! Converts optimized IR to WebAssembly Text (WAT) format.
//!
//! Design principles:
//! - Simple and correct (not optimized for size/speed yet)
//! - Stack-based (natural fit with WASM)
//! - Type-neutral (all values as i32 for now)
//! - Produces valid, verifiable WAT
//!
//! IR → WASM Mapping:
//! LoadConstInt(n)  → i32.const n
//! LoadConstFloat(f)→ f32.const f
//! Add              → i32.add / f32.add
//! Sub              → i32.sub / f32.sub
//! Mul              → i32.mul / f32.mul
//! Div              → i32.div_s / f32.div
//! Mod              → i32.rem_s
//! Return           → return
//! etc.

use crate::ir::{IRInstr, IRModule};
use std::collections::{HashMap, HashSet};

/// Memory allocator for strings (simple linear allocator)
pub struct MemoryAllocator {
    offset: usize,
    strings: HashMap<String, (usize, usize)>, // string -> (ptr, len)
    /// Insertion order, so the data section and generated code are byte-for-byte
    /// reproducible. Iterating `strings` directly would emit segments in hash
    /// order, which changes between runs and makes output diffs useless.
    order: Vec<String>,
}

impl MemoryAllocator {
    fn new() -> Self {
        Self {
            offset: 0,
            strings: HashMap::new(),
            order: Vec::new(),
        }
    }

    fn allocate_string(&mut self, s: &str) -> (usize, usize) {
        if let Some(&entry) = self.strings.get(s) {
            return entry;
        }

        let ptr = self.offset;
        let len = s.len();
        self.strings.insert(s.to_string(), (ptr, len));
        self.order.push(s.to_string());
        self.offset += len;
        (ptr, len)
    }

    fn get_data_section(&self) -> String {
        let mut data = String::new();

        for s in &self.order {
            let Some(&(ptr, _len)) = self.strings.get(s) else {
                continue;
            };
            // Escape string for WAT data section
            let escaped = escape_wat_string(s);
            data.push_str(&format!("  (data (i32.const {}) \"{}\")\n", ptr, escaped));
        }

        data
    }
}

/// Whether the module uses any array instruction, and so needs the heap.
fn uses_arrays(module: &IRModule) -> bool {
    module.functions.iter().any(|f| {
        f.instructions.iter().any(|i| {
            matches!(
                i,
                IRInstr::NewArray
                    | IRInstr::StoreElem
                    | IRInstr::LoadElem
                    | IRInstr::ArrayLen
                    | IRInstr::NewRecord { .. }
                    | IRInstr::LoadField { .. }
                    | IRInstr::StoreField { .. }
            )
        })
    })
}

/// The bump allocator, emitted only when a module actually allocates.
///
/// It is written in WebAssembly rather than added as a host import on purpose:
/// every runtime - the two Node ones, the playground, the CLI's generated
/// runner, and each test harness - would otherwise have to grow a matching
/// `host_alloc`, and one that a runtime forgets turns into a module that fails to
/// instantiate. `memory.grow` reaches the module's own memory, so nothing outside
/// the module has to know.
///
/// There is no free. Memory is handed out and never returned, so a program that
/// allocates in a loop runs out. That is a real limit rather than a detail: a
/// full allocator needs regions and reuse, which is worth doing once arrays are
/// used for something.
fn emit_allocator(heap_start: usize) -> String {
    format!(
        r#"  ;; Bump allocator. No free: see emit_allocator.
  (global $heap (mut i32) (i32.const {heap_start}))
  (func $__alloc (param $n i32) (result i32)
    (local $ptr i32)
    ;; Round the request up to a 4-byte boundary, so every element stays aligned.
    ;; The mask is -4, not 4: this is a bitwise AND against a mask of the low bits
    ;; to clear, not a rounding constant. With 4, every multiple-of-8 size - which
    ;; is every array header - came out as zero and the heap never moved.
    local.get $n
    i32.const 3
    i32.add
    i32.const -4
    i32.and
    local.set $n
    global.get $heap
    local.tee $ptr
    local.get $n
    i32.add
    global.set $heap
    ;; Grow memory when the new high-water mark is past the end. `memory.size` and
    ;; `memory.grow` operate on this module's own memory, which is why no import
    ;; is involved.
    global.get $heap
    memory.size
    i32.const 65536
    i32.mul
    i32.gt_s
    if
      global.get $heap
      memory.size
      i32.const 65536
      i32.mul
      i32.sub
      i32.const 65536
      i32.add
      i32.const 65535
      i32.div_u
      memory.grow
      drop
    end
    local.get $ptr)

"#
    )
}

/// Generate WASM module from IR
pub fn generate_wasm_module(module: &IRModule) -> String {
    let mut wasm = String::new();
    let mut allocator = MemoryAllocator::new();

    // First pass: collect all strings
    for func in &module.functions {
        for instr in &func.instructions {
            if let IRInstr::LoadConstString(s) = instr {
                allocator.allocate_string(s);
            }
        }
    }

    // Module header
    wasm.push_str("(module\n");

    // Collect all stdlib imports needed (MUST come before memory and data)
    let imports = collect_stdlib_imports(module);

    // Generate imports first (WASM requires imports to come first)
    for import in &imports {
        wasm.push_str(&generate_import(import));
    }

    if !imports.is_empty() {
        wasm.push('\n');
    }

    // Export memory (1 page = 64KB, should be enough for now)
    wasm.push_str("  (memory (export \"memory\") 1)\n\n");

    // Add data section if there are strings (comes after memory definition)
    let data_section = allocator.get_data_section();
    if !data_section.is_empty() {
        wasm.push_str(&data_section);
        wasm.push('\n');
    }

    // The heap starts where the static data ended, so an allocation can never
    // land on top of a string literal.
    if uses_arrays(module) {
        wasm.push_str(&emit_allocator(allocator.offset));
    }

    // Generate each function. Every function shares the module-level
    // allocator: the data section above was emitted from that one layout, so a
    // per-function allocator would restart at offset 0 and hand functions
    // pointers into the wrong string.
    for func in &module.functions {
        wasm.push_str(&generate_function(
            func.name.as_str(),
            &func.instructions,
            &allocator,
            func.param_count, // STEP 46: Pass param count
            func.local_count,
        ));
        wasm.push('\n');
    }

    // Module footer
    wasm.push_str(")\n");

    wasm
}

/// Collect all stdlib function calls from the module
fn collect_stdlib_imports(module: &IRModule) -> HashSet<String> {
    let mut imports = HashSet::new();

    for func in &module.functions {
        for instr in &func.instructions {
            match instr {
                IRInstr::CallStd(name) => {
                    imports.insert(name.clone());
                }
                IRInstr::CallAI(name) => {
                    // STEP 52: Collect AI function imports
                    imports.insert(name.clone());
                }
                IRInstr::CallWeb3(name) => {
                    // STEP 53: Collect Web3 function imports
                    imports.insert(name.clone());
                }
                IRInstr::CallFS(name) => {
                    // STEP 54: Collect file system function imports
                    imports.insert(name.clone());
                }
                IRInstr::Panic => {
                    // STEP 48: Include panic in imports
                    imports.insert("panic".to_string());
                }
                _ => {}
            }
        }
    }

    imports
}

/// Generate WASM import declaration for a stdlib function
fn generate_import(func_name: &str) -> String {
    // Handle different stdlib functions with their signatures
    match func_name {
        // Core I/O
        "print" => {
            "  (import \"env\" \"print_str\" (func $print (param i32 i32)))\n".to_string()
        }
        "println" => {
            "  (import \"env\" \"println_str\" (func $println (param i32 i32)))\n".to_string()
        }
        "print_int" => {
            "  (import \"env\" \"print_int\" (func $print_int (param i32)))\n".to_string()
        }
        "println_int" => {
            "  (import \"env\" \"println_int\" (func $println_int (param i32)))\n".to_string()
        }
        // A string the host already wrote into linear memory arrives as a
        // single pointer to a NUL-terminated buffer, so these take one value
        // rather than the (ptr, len) pair the literal form needs.
        "print_cstr" => {
            "  (import \"env\" \"print_cstr\" (func $print_cstr (param i32)))\n".to_string()
        }
        "println_cstr" => {
            "  (import \"env\" \"println_cstr\" (func $println_cstr (param i32)))\n".to_string()
        }
        "input" => {
            "  (import \"env\" \"input\" (func $input (result i32)))\n".to_string()
        }
        "len" => {
            "  (import \"env\" \"len\" (func $len (param i32) (result i32)))\n".to_string()
        }
        // Text equality takes two (ptr, len) pairs. Lowering materialises the
        // length of a host string with `len` before calling this, so every
        // operand arrives in the same shape.
        "string_eq" => {
            "  (import \"env\" \"string_eq\" (func $string_eq (param i32 i32 i32 i32) (result i32)))\n".to_string()
        }
        "exit" => {
            "  (import \"env\" \"exit\" (func $exit (param i32)))\n".to_string()
        }
        "panic" => {
            // STEP 48: Panic import - takes ptr and len for error message
            "  (import \"env\" \"panic\" (func $panic (param i32 i32)))\n".to_string()
        }

        // Math functions
        "abs" => {
            "  (import \"env\" \"abs\" (func $abs (param i32) (result i32)))\n".to_string()
        }
        "pow" => {
            "  (import \"env\" \"pow\" (func $pow (param i32 i32) (result i32)))\n".to_string()
        }
        "sqrt" => {
            "  (import \"env\" \"sqrt\" (func $sqrt (param i32) (result i32)))\n".to_string()
        }
        "min" => {
            "  (import \"env\" \"min\" (func $min (param i32 i32) (result i32)))\n".to_string()
        }
        "max" => {
            "  (import \"env\" \"max\" (func $max (param i32 i32) (result i32)))\n".to_string()
        }
        "rand" => {
            "  (import \"env\" \"rand\" (func $rand (param i32) (result i32)))\n".to_string()
        }

        // Time functions
        "time" => {
            "  (import \"env\" \"time\" (func $time (result i32)))\n".to_string()
        }
        "sleep" => {
            "  (import \"env\" \"sleep\" (func $sleep (param i32)))\n".to_string()
        }

        // Crypto functions
        "hash" => {
            "  (import \"env\" \"hash\" (func $hash (param i32 i32) (result i32)))\n".to_string()
        }
        "keccak" => {
            "  (import \"env\" \"keccak\" (func $keccak (param i32 i32) (result i32)))\n".to_string()
        }
        "sha256" => {
            "  (import \"env\" \"sha256\" (func $sha256 (param i32 i32) (result i32)))\n".to_string()
        }

        // STEP 52: AI functions
        "ai.generate" => {
            "  (import \"env\" \"ai_generate\" (func $ai_generate (param i32 i32) (result i32)))\n".to_string()
        }
        "ai.embed" => {
            "  (import \"env\" \"ai_embed\" (func $ai_embed (param i32 i32) (result i32)))\n".to_string()
        }
        "ai.classify" => {
            "  (import \"env\" \"ai_classify\" (func $ai_classify (param i32 i32) (result i32)))\n".to_string()
        }

        // STEP 53: Web3 functions
        "web3.wallet" => {
            "  (import \"env\" \"web3_wallet\" (func $web3_wallet (result i32)))\n".to_string()
        }
        "web3.sign" => {
            "  (import \"env\" \"web3_sign\" (func $web3_sign (param i32 i32) (result i32)))\n".to_string()
        }
        "web3.verify" => {
            "  (import \"env\" \"web3_verify\" (func $web3_verify (param i32 i32 i32 i32) (result i32)))\n".to_string()
        }
        "web3.keccak" => {
            "  (import \"env\" \"web3_keccak\" (func $web3_keccak (param i32 i32) (result i32)))\n".to_string()
        }
        "web3.balance" => {
            "  (import \"env\" \"web3_balance\" (func $web3_balance (param i32) (result i32)))\n".to_string()
        }
        "web3.send" => {
            "  (import \"env\" \"web3_send\" (func $web3_send (param i32 i32) (result i32)))\n".to_string()
        }

        // STEP 54: File system functions
        "fs.read" => {
            "  (import \"env\" \"fs_read\" (func $fs_read (param i32 i32) (result i32)))\n".to_string()
        }
        "fs.write" => {
            "  (import \"env\" \"fs_write\" (func $fs_write (param i32 i32 i32 i32) (result i32)))\n".to_string()
        }
        "fs.delete" => {
            "  (import \"env\" \"fs_delete\" (func $fs_delete (param i32 i32) (result i32)))\n".to_string()
        }

        _ => {
            // Default: function with one i32 parameter
            format!("  (import \"env\" \"{}\" (func ${} (param i32)))\n", func_name, func_name)
        }
    }
}

/// Generate a single function in WASM
pub fn generate_function(
    name: &str,
    instrs: &[IRInstr],
    allocator: &MemoryAllocator,
    param_count: usize, // STEP 46: Number of parameters
    local_count: usize,
) -> String {
    // The array scratch locals at the end of the function, which lowering
    // reserved by raising `local_count`: base, index, value, a copy of the stack
    // top, and the element count.
    let scratch = local_count.saturating_sub(5);
    let mut func_def = String::new();

    // STEP 49: Sanitize function names for WASM (replace dots with underscores)
    let wasm_func_name = name.replace('.', "_");

    // STEP 46: Function definition with parameters and result
    // Parameters are the first `param_count` locals
    func_def.push_str(&format!("  (func ${}", wasm_func_name));

    // Add parameters (all as i32 for V1)
    for _ in 0..param_count {
        func_def.push_str(" (param i32)");
    }

    // Add result type
    func_def.push_str(" (result i32)\n");

    // STEP 46: Declare non-parameter local variables
    // In WASM, parameters are already declared, so we only need to declare
    // locals that are NOT parameters
    let non_param_locals = local_count.saturating_sub(param_count);

    if non_param_locals > 0 {
        func_def.push_str("    (local");
        for _ in 0..non_param_locals {
            func_def.push_str(" i32");
        }
        func_def.push_str(")\n");
    }

    // Generate function body
    let body = generate_body(instrs, allocator, scratch);
    func_def.push_str(&body);

    // Function close
    func_def.push_str("  )\n");

    // Export function (use original name for export)
    func_def.push_str(&format!(
        "  (export \"{}\" (func ${}))\n",
        name, wasm_func_name
    ));

    func_def
}

/// Generate function body from IR instructions
fn generate_body(instrs: &[IRInstr], allocator: &MemoryAllocator, scratch: usize) -> String {
    let (base, index, value, dup, len) =
        (scratch, scratch + 1, scratch + 2, scratch + 3, scratch + 4);
    let mut body = String::new();

    for instr in instrs {
        match instr {
            // Constants
            IRInstr::LoadConstInt(n) => {
                body.push_str(&format!("    i32.const {}\n", n));
            }
            IRInstr::LoadConstFloat(f) => {
                body.push_str(&format!("    f32.const {}\n", f));
            }
            IRInstr::LoadConstBool(b) => {
                let value = if *b { 1 } else { 0 };
                body.push_str(&format!("    i32.const {}\n", value));
            }
            IRInstr::LoadConstString(s) => {
                // Load string as (ptr, len) for print_str
                if let Some(&(ptr, len)) = allocator.strings.get(s) {
                    body.push_str(&format!(
                        "    i32.const {}  ;; ptr to \"{}\"\n",
                        ptr,
                        escape_string(s)
                    ));
                    body.push_str(&format!("    i32.const {}  ;; len\n", len));
                } else {
                    // Fallback: string not in allocator (shouldn't happen)
                    body.push_str(&format!(
                        "    i32.const 0  ;; string not found: {}\n",
                        escape_string(s)
                    ));
                    body.push_str("    i32.const 0\n");
                }
            }

            // Variables
            IRInstr::LoadVar(name) => {
                body.push_str(&format!("    local.get ${}\n", name));
            }
            IRInstr::StoreVar(name) => {
                body.push_str(&format!("    local.set ${}\n", name));
            }
            IRInstr::LoadLocal(slot) => {
                body.push_str(&format!(
                    "    local.get {}  ;; load from slot {}\n",
                    slot, slot
                ));
            }
            IRInstr::StoreLocal(slot) => {
                body.push_str(&format!(
                    "    local.set {}  ;; store to slot {}\n",
                    slot, slot
                ));
            }

            // Arithmetic (i32)
            IRInstr::Add => {
                body.push_str("    i32.add\n");
            }
            IRInstr::Sub => {
                body.push_str("    i32.sub\n");
            }
            IRInstr::Mul => {
                body.push_str("    i32.mul\n");
            }
            IRInstr::Div => {
                body.push_str("    i32.div_s\n");
            }
            IRInstr::Mod => {
                body.push_str("    i32.rem_s\n");
            }

            // Comparison (i32)
            IRInstr::Eq => {
                body.push_str("    i32.eq\n");
            }
            IRInstr::Ne => {
                body.push_str("    i32.ne\n");
            }
            IRInstr::EqZero => {
                body.push_str("    i32.eqz\n");
            }
            IRInstr::Lt => {
                body.push_str("    i32.lt_s\n");
            }
            IRInstr::Le => {
                body.push_str("    i32.le_s\n");
            }
            IRInstr::Gt => {
                body.push_str("    i32.gt_s\n");
            }
            IRInstr::Ge => {
                body.push_str("    i32.ge_s\n");
            }

            // Logical
            IRInstr::And => {
                body.push_str("    i32.and\n");
            }
            IRInstr::Or => {
                body.push_str("    i32.or\n");
            }
            IRInstr::Not => {
                // NOT is: xor with 1
                body.push_str("    i32.const 1\n");
                body.push_str("    i32.xor\n");
            }

            // Structured control flow. Lowering emits the same constructs and
            // records branch depths relative to the innermost open construct,
            // which is exactly what WASM `br` expects, so these map directly.
            IRInstr::BlockStart => {
                body.push_str("    block\n");
            }
            IRInstr::BlockEnd => {
                body.push_str("    end\n");
            }
            IRInstr::IfStart => {
                body.push_str("    if\n");
            }
            IRInstr::ElseStart => {
                body.push_str("    else\n");
            }
            IRInstr::IfEnd => {
                body.push_str("    end\n");
            }
            IRInstr::LoopStart => {
                // A `loop` needs a surrounding `block` to branch out of:
                // `br` to a `loop` jumps back to its start, never past it.
                body.push_str("    block\n");
                body.push_str("    loop\n");
            }
            IRInstr::LoopEnd => {
                body.push_str("    end\n");
                body.push_str("    end\n");
            }
            IRInstr::Br(depth) => {
                body.push_str(&format!("    br {}\n", depth));
            }
            IRInstr::BrIfFalse(depth) => {
                body.push_str("    i32.eqz\n");
                body.push_str(&format!("    br_if {}\n", depth));
            }

            // Absolute-index control flow. Lowering no longer emits these;
            // see the note in ir.rs. Treating an index as a relative depth is
            // wrong, so refuse rather than emit a module that silently
            // misbehaves.
            IRInstr::Jump(target) => {
                body.push_str(&format!(
                    "    unreachable  ;; internal error: Jump({target}) has no structured lowering\n"
                ));
            }
            IRInstr::JumpIfFalse(target) => {
                body.push_str(&format!(
                    "    unreachable  ;; internal error: JumpIfFalse({target}) has no structured lowering\n"
                ));
            }

            // Function calls
            IRInstr::Call(func_name, _arg_count) => {
                // STEP 49: Sanitize function names for WASM (replace dots with underscores)
                let wasm_func_name = func_name.replace('.', "_");
                body.push_str(&format!("    call ${}\n", wasm_func_name));
            }

            // Stdlib calls
            IRInstr::CallStd(func_name) => {
                body.push_str(&format!("    call ${}\n", func_name));
            }

            // STEP 52: AI calls
            IRInstr::CallAI(func_name) => {
                // Sanitize AI function names (ai.generate -> ai_generate)
                let wasm_func_name = func_name.replace('.', "_");
                body.push_str(&format!("    call ${}\n", wasm_func_name));
            }

            // STEP 53: Web3 calls
            IRInstr::CallWeb3(func_name) => {
                // Sanitize Web3 function names (web3.wallet -> web3_wallet)
                let wasm_func_name = func_name.replace('.', "_");
                body.push_str(&format!("    call ${}\n", wasm_func_name));
            }

            // STEP 54: File system calls
            IRInstr::CallFS(func_name) => {
                // Sanitize FS function names (fs.read -> fs_read)
                let wasm_func_name = func_name.replace('.', "_");
                body.push_str(&format!("    call ${}\n", wasm_func_name));
            }

            // Return
            IRInstr::Return => {
                body.push_str("    return\n");
            }

            // STEP 48: Panic
            IRInstr::Panic => {
                // Stack has (ptr, len) from LoadConstString
                // Call the panic function which will abort execution
                body.push_str("    call $panic\n");
                // Panic never returns, but WASM requires unreachable after a call that doesn't return
                body.push_str("    unreachable\n");
            }

            // Stack manipulation
            IRInstr::Pop => {
                body.push_str("    drop\n");
            }
            IRInstr::Dup => {
                // WebAssembly has no `dup`, and no way to address the stack, so
                // the copy has to go through a local. `tee` leaves the original
                // in place and the `get` pushes the copy on top of it.
                body.push_str(&format!("    local.tee {dup}\n"));
                body.push_str(&format!("    local.get {dup}\n"));
            }

            // Special
            IRInstr::NewArray => {
                // count -> header address
                //
                // The header is a length word followed by `count` slots, so it is
                // four bytes per element plus the length.
                //
                // The count is stashed in a local first, because the size
                // arithmetic consumes it and the header still has to be told how
                // long the array is.
                body.push_str(&format!("    local.set {len}\n"));
                body.push_str(&format!("    local.get {len}\n"));
                body.push_str("    i32.const 4\n");
                body.push_str("    i32.mul\n");
                body.push_str("    i32.const 4\n");
                body.push_str("    i32.add\n");
                body.push_str("    call $__alloc\n");
                body.push_str(&format!("    local.set {dup}\n"));
                body.push_str(&format!("    local.get {dup}\n"));
                body.push_str(&format!("    local.get {len}\n"));
                body.push_str("    i32.store offset=0\n");
                body.push_str(&format!("    local.get {dup}\n"));
            }
            IRInstr::StoreElem => {
                // base, index, value -> ()
                //
                // The element address is base + 4 + index * 4, but the value is
                // on top of the index and base, and `i32.store` needs the address
                // on top of the value. WebAssembly has no way to swap or to drop
                // to a stack slot, so the three values go through the scratch
                // locals that lowering reserved at the end of this function -
                // see the note on StoreElem in lowering.
                body.push_str(&format!("    local.set {value}\n"));
                body.push_str(&format!("    local.set {index}\n"));
                body.push_str(&format!("    local.set {base}\n"));
                body.push_str(&format!("    local.get {base}\n"));
                body.push_str(&format!("    local.get {index}\n"));
                body.push_str("    i32.const 4\n");
                body.push_str("    i32.mul\n");
                body.push_str("    i32.add\n");
                body.push_str("    i32.const 4\n");
                body.push_str("    i32.add\n");
                body.push_str(&format!("    local.get {value}\n"));
                body.push_str("    i32.store offset=0\n");
            }
            IRInstr::LoadElem => {
                // index, base -> value
                body.push_str("    i32.const 4\n");
                body.push_str("    i32.mul\n");
                body.push_str("    i32.add\n");
                body.push_str("    i32.const 4\n");
                body.push_str("    i32.add\n");
                body.push_str("    i32.load offset=0\n");
            }
            IRInstr::ArrayLen => {
                // base -> length, which is the first word of the header.
                body.push_str("    i32.load offset=0\n");
            }
            IRInstr::NewRecord { name, arity } => {
                // -> address
                //
                // Four bytes per field and no header: a record's address is its
                // first field, so `p.x` is `i32.load offset=0` and there is no
                // length to write. The same `$__alloc` arrays use, so a module
                // that builds a record and a module that builds an array share
                // one heap.
                //
                // The size comes from the instruction rather than the stack: an
                // arity pushed by the caller would sit under the returned address
                // and be consumed as an operand by the first store.
                body.push_str(&format!("    ;; record {name}, {} field(s)\n", arity));
                body.push_str(&format!("    i32.const {}\n", arity * 4));
                body.push_str("    call $__alloc\n");
            }
            IRInstr::LoadField { offset } => {
                // base -> value
                body.push_str(&format!("    i32.load offset={offset}\n"));
            }
            IRInstr::StoreField { offset } => {
                // base, value -> ()
                //
                // `i32.store` wants the value on top of the address and the value
                // is already on top of the base, so it goes through the same
                // scratch local `StoreElem` uses. WebAssembly has no way to swap.
                body.push_str(&format!("    local.set {value}\n"));
                body.push_str(&format!("    local.get {value}\n"));
                body.push_str(&format!("    i32.store offset={offset}\n"));
            }

            IRInstr::Nop => {
                body.push_str("    nop\n");
            }
        }
    }

    body
}

/// Escape strings for WAT comments
fn escape_string(s: &str) -> String {
    s.replace("\\", "\\\\")
        .replace("\"", "\\\"")
        .replace("\n", "\\n")
        .replace("\r", "\\r")
}

/// Escape strings for WAT data section
fn escape_wat_string(s: &str) -> String {
    let mut result = String::new();

    for byte in s.bytes() {
        match byte {
            b'\"' => result.push_str("\\\""),
            b'\\' => result.push_str("\\\\"),
            b'\n' => result.push_str("\\n"),
            b'\r' => result.push_str("\\r"),
            b'\t' => result.push_str("\\t"),
            32..=126 => result.push(byte as char),
            _ => result.push_str(&format!("\\{:02x}", byte)),
        }
    }

    result
}

/// Generate standalone WAT function (for testing)
pub fn generate_wat(function_name: &str, instrs: &[IRInstr]) -> String {
    let mut wat = String::new();

    wat.push_str("(module\n");
    wat.push_str(&format!("  (func ${} (result i32)\n", function_name));

    for instr in instrs {
        match instr {
            IRInstr::LoadConstInt(n) => {
                wat.push_str(&format!("    i32.const {}\n", n));
            }
            IRInstr::Add => {
                wat.push_str("    i32.add\n");
            }
            IRInstr::Sub => {
                wat.push_str("    i32.sub\n");
            }
            IRInstr::Mul => {
                wat.push_str("    i32.mul\n");
            }
            IRInstr::Div => {
                wat.push_str("    i32.div_s\n");
            }
            IRInstr::Mod => {
                wat.push_str("    i32.rem_s\n");
            }
            IRInstr::Eq => {
                wat.push_str("    i32.eq\n");
            }
            IRInstr::Ne => {
                wat.push_str("    i32.ne\n");
            }
            IRInstr::EqZero => {
                wat.push_str("    i32.eqz\n");
            }
            IRInstr::Lt => {
                wat.push_str("    i32.lt_s\n");
            }
            IRInstr::Le => {
                wat.push_str("    i32.le_s\n");
            }
            IRInstr::Gt => {
                wat.push_str("    i32.gt_s\n");
            }
            IRInstr::Ge => {
                wat.push_str("    i32.ge_s\n");
            }
            IRInstr::Return => {
                wat.push_str("    return\n");
            }
            _ => {}
        }
    }

    wat.push_str("  )\n");
    wat.push_str(&format!(
        "  (export \"{}\" (func ${}))\n",
        function_name, function_name
    ));
    wat.push_str(")\n");

    wat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::IRInstr;

    #[test]
    fn test_generate_wat_simple_add() {
        let instrs = vec![
            IRInstr::LoadConstInt(5),
            IRInstr::LoadConstInt(3),
            IRInstr::Add,
            IRInstr::Return,
        ];

        let wat = generate_wat("add_test", &instrs);

        // Verify it contains expected WASM instructions
        assert!(wat.contains("i32.const 5"));
        assert!(wat.contains("i32.const 3"));
        assert!(wat.contains("i32.add"));
        assert!(wat.contains("return"));
        assert!(wat.contains("(export \"add_test\""));
    }

    #[test]
    fn test_generate_wat_multiplication() {
        let instrs = vec![
            IRInstr::LoadConstInt(4),
            IRInstr::LoadConstInt(5),
            IRInstr::Mul,
            IRInstr::Return,
        ];

        let wat = generate_wat("mul_test", &instrs);

        assert!(wat.contains("i32.const 4"));
        assert!(wat.contains("i32.const 5"));
        assert!(wat.contains("i32.mul"));
        assert!(wat.contains("(export \"mul_test\""));
    }

    #[test]
    fn test_generate_wat_comparison() {
        let instrs = vec![
            IRInstr::LoadConstInt(5),
            IRInstr::LoadConstInt(3),
            IRInstr::Lt,
            IRInstr::Return,
        ];

        let wat = generate_wat("cmp_test", &instrs);

        assert!(wat.contains("i32.lt_s"));
        assert!(wat.contains("(export \"cmp_test\""));
    }

    #[test]
    fn test_generate_wasm_module() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("test".to_string());
        func.add_instruction(IRInstr::LoadConstInt(42));
        func.add_instruction(IRInstr::Return);
        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        assert!(wasm.contains("(module"));
        assert!(wasm.contains("(memory (export \"memory\")"));
        assert!(wasm.contains("(func $test"));
        assert!(wasm.contains("i32.const 42"));
        assert!(wasm.contains("(export \"test\""));
        assert!(wasm.contains(")"));
    }

    #[test]
    fn test_stdlib_call() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());

        // print(42)
        func.add_instruction(IRInstr::LoadConstInt(42));
        func.add_instruction(IRInstr::CallStd("print".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);

        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        // Should have import for print_str (not print anymore)
        assert!(wasm.contains("(import \"env\" \"print_str\""));
        assert!(wasm.contains("call $print"));
        assert!(wasm.contains("(memory (export \"memory\")"));
    }

    #[test]
    fn test_string_constant() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());

        // print("Hello ASTRIXA")
        func.add_instruction(IRInstr::LoadConstString("Hello ASTRIXA".to_string()));
        func.add_instruction(IRInstr::CallStd("print".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);

        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        // Should have data section with the string
        assert!(wasm.contains("(data"));
        assert!(wasm.contains("Hello ASTRIXA"));
        // Should have memory export
        assert!(wasm.contains("(memory (export \"memory\")"));
        // Should have print_str import
        assert!(wasm.contains("(import \"env\" \"print_str\""));
    }

    #[test]
    fn test_multiple_stdlib_calls() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());

        // print("Hello") print("World")
        func.add_instruction(IRInstr::LoadConstString("Hello".to_string()));
        func.add_instruction(IRInstr::CallStd("print".to_string()));
        func.add_instruction(IRInstr::LoadConstString("World".to_string()));
        func.add_instruction(IRInstr::CallStd("print".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);

        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        // Should have imports for print_str
        assert!(wasm.contains("(import \"env\" \"print_str\""));
        // Should have data for both strings
        assert!(wasm.contains("Hello"));
        assert!(wasm.contains("World"));
    }

    #[test]
    fn test_escape_string() {
        let s = "Hello \"world\" with \\ backslash";
        let escaped = escape_string(s);

        assert!(escaped.contains("\\\""));
        assert!(escaped.contains("\\\\"));
    }

    #[test]
    fn test_escape_wat_string() {
        let s = "Hello\nWorld";
        let escaped = escape_wat_string(s);

        assert!(escaped.contains("\\n"));
    }
}
