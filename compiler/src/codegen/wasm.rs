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

// Keep the public structured diagnostic type by value for API compatibility.
#![allow(clippy::result_large_err)]

use crate::abi::CompileOptions;
use crate::ir::{IRInstr, IRModule};
use std::collections::{BTreeSet, HashMap};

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

    /// Lay a literal out in the data section and return `(ptr, len)`.
    ///
    /// The `+ 1` is the whole of RFC 0009: a literal is stored NUL-terminated, so
    /// its *address* is a complete string and one `i32` can carry it. Without the
    /// reserved byte the literals run together — `"one"` at 0 and `"two"` at 3 —
    /// and nothing in memory says where either ends, which is the entire reason a
    /// literal used to need its length carried beside it as a second value.
    ///
    /// Two equal literals share an address, so `==` could be a pointer comparison.
    /// It is not done that way: `string_eq` still scans, because interning is an
    /// allocator detail and a language should not let a reader depend on it.
    fn allocate_string(&mut self, s: &str) -> (usize, usize) {
        if let Some(&entry) = self.strings.get(s) {
            return entry;
        }

        let ptr = self.offset;
        let len = s.len();
        self.strings.insert(s.to_string(), (ptr, len));
        self.order.push(s.to_string());
        // One byte for the terminator `get_data_section` emits below. Reserving it
        // here is what keeps the next literal from starting inside this one's text.
        self.offset += len + 1;
        (ptr, len)
    }

    fn get_data_section(&self) -> String {
        let mut data = String::new();

        for s in &self.order {
            let Some(&(ptr, _len)) = self.strings.get(s) else {
                continue;
            };
            // Escape string for WAT data section, then terminate it. The terminator
            // is what makes `ptr` alone readable as a string by the host and by
            // `len`, and it is emitted unconditionally rather than only when the
            // literal needs it, so the two agree about where every literal ends.
            let escaped = escape_wat_string(s);
            data.push_str(&format!(
                "  (data (i32.const {}) \"{}\\00\")\n",
                ptr, escaped
            ));
        }

        data
    }
}

/// The bump allocator - and the *only* allocator over the module's heap.
///
/// It is written in WebAssembly rather than added as a host import on purpose:
/// every runtime - the two Node ones, the playground, the CLI's generated
/// runner, and each test harness - would otherwise have to grow a matching
/// `host_alloc`, and one that a runtime forgets turns into a module that fails to
/// instantiate. `memory.grow` reaches the module's own memory, so nothing outside
/// the module has to know.
///
/// It is also *exported* as `__alloc`, and every host that writes a string into
/// the module (`ai.generate`, `web3.wallet`, `fs.read`, ...) allocates through
/// it. The host used to keep its own bump cursor starting at the end of
/// linear memory while this one started after the static data and grew upward
/// through the same memory: after enough array or record allocations the module
/// heap walked into the host's region and overwrote live host strings, which then
/// printed as empty or garbage text. One cursor, one authority: the host asks
/// this function for a block the same way the module asks for one, so the two
/// can never meet.
///
/// The module calls it reentrantly-safe: a host builtin may invoke the export
/// while `main` is on the stack, and that is just a call into the instance -
/// WebAssembly allows it, and the allocator's only state is the `$heap` global
/// below. Calling it is preferable to duplicating allocation logic in each host,
/// because a copy can drift and a drift is exactly the overlap this export
/// removes.
///
/// Every failure mode is a trap, never a bad pointer: a request too large to
/// round up in `i32`, a cursor that would wrap past 2^32, or a `memory.grow`
/// the engine refuses. `unreachable` is a core instruction, so the checks cost
/// every runtime nothing and a failed allocation stops the program where it
/// happened rather than handing back an address into whatever follows.
///
/// There is no free. Memory is handed out and never returned, so a program that
/// allocates in a loop runs out. That is a real limit rather than a detail: a
/// full allocator needs regions and reuse, which is worth doing once arrays are
/// used for something.
fn emit_allocator(heap_start: usize) -> String {
    format!(
        r#"  ;; Bump allocator, exported as `__alloc` for hosts. No free: see emit_allocator.
  (global $heap (mut i32) (i32.const {heap_start}))
  (func $__alloc (export "__alloc") (param $n i32) (result i32)
    (local $ptr i32)
    ;; Refuse a request whose 4-byte rounding would overflow i32. Without this
    ;; the `+ 3` below wraps, the mask rounds the wreckage down to a small
    ;; block, and the caller is handed a pointer into live data.
    local.get $n
    i32.const 2147483644
    i32.gt_u
    if
      unreachable
    end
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
    ;; The cursor plus the size must not wrap past 2^32. It cannot with the
    ;; rounding guard above and a cursor inside memory, but a guard that is
    ;; merely *probably* unnecessary is how a silent overlap gets back in.
    global.get $heap
    local.get $ptr
    i32.lt_u
    if
      unreachable
    end
    ;; Grow memory when the new high-water mark is past the end. `memory.size` and
    ;; `memory.grow` operate on this module's own memory, which is why no import
    ;; is involved. The page count is a ceiling division of the shortfall.
    global.get $heap
    memory.size
    i32.const 65536
    i32.mul
    i32.gt_u
    if
      global.get $heap
      memory.size
      i32.const 65536
      i32.mul
      i32.sub
      i32.const 65535
      i32.add
      i32.const 65536
      i32.div_u
      memory.grow
      ;; `memory.grow` hands back -1 when the engine refuses - the 4GiB ceiling,
      ;; or an engine without enough to give. Dropping that and returning the
      ;; pointer anyway is how a program writes into the void; the trap is the
      ;; honest answer.
      i32.const -1
      i32.eq
      if
        unreachable
      end
    end
    local.get $ptr)

"#
    )
}

fn emit_string_concat_helpers() -> &'static str {
    r#"  ;; Strings are NUL-terminated UTF-8; copy bytes, not Unicode scalar values.
  (func $__astrixa$internal$str_len (param $ptr i32) (result i32)
    (local $length i32)
    (block $done
      (loop $scan
        ;; Check the address's page before reading. Reaching memory's end without
        ;; a terminator traps instead of wrapping or silently truncating.
        local.get $ptr
        i32.const 16
        i32.shr_u
        memory.size
        i32.ge_u
        if
          unreachable
        end
        local.get $ptr
        i32.load8_u
        i32.eqz
        br_if $done
        ;; __alloc accepts at most 2147483644 bytes after its 4-byte rounding
        ;; guard, so a longer operand can never produce a representable result.
        local.get $length
        i32.const 2147483643
        i32.ge_u
        if
          unreachable
        end
        ;; A non-terminated string at the final wasm32 address must not wrap.
        local.get $ptr
        i32.const -1
        i32.eq
        if
          unreachable
        end
        local.get $length
        i32.const 1
        i32.add
        local.set $length
        local.get $ptr
        i32.const 1
        i32.add
        local.set $ptr
        br $scan
      )
    )
    local.get $length
  )

  (func $__astrixa$internal$str_concat
    (param $left i32)
    (param $right i32)
    (result i32)
    (local $left_len i32)
    (local $right_len i32)
    (local $total i32)
    (local $dest i32)
    (local $index i32)
    local.get $left
    call $__astrixa$internal$str_len
    local.set $left_len
    local.get $right
    call $__astrixa$internal$str_len
    local.set $right_len
    ;; Leave room for the terminator and allocator rounding without overflow.
    local.get $left_len
    i32.const 2147483643
    local.get $right_len
    i32.sub
    i32.gt_u
    if
      unreachable
    end
    local.get $left_len
    local.get $right_len
    i32.add
    i32.const 1
    i32.add
    local.tee $total
    call $__alloc
    local.set $dest
    i32.const 0
    local.set $index
    (block $left_done
      (loop $copy_left
        local.get $index
        local.get $left_len
        i32.ge_u
        br_if $left_done
        local.get $dest
        local.get $index
        i32.add
        local.get $left
        local.get $index
        i32.add
        i32.load8_u
        i32.store8
        local.get $index
        i32.const 1
        i32.add
        local.set $index
        br $copy_left
      )
    )
    i32.const 0
    local.set $index
    (block $right_done
      (loop $copy_right
        local.get $index
        local.get $right_len
        i32.ge_u
        br_if $right_done
        local.get $dest
        local.get $left_len
        i32.add
        local.get $index
        i32.add
        local.get $right
        local.get $index
        i32.add
        i32.load8_u
        i32.store8
        local.get $index
        i32.const 1
        i32.add
        local.set $index
        br $copy_right
      )
    )
    local.get $dest
    local.get $total
    i32.add
    i32.const 1
    i32.sub
    i32.const 0
    i32.store8
    local.get $dest
  )

"#
}

/// Generate WASM module from IR
pub fn generate_wasm_module(module: &IRModule) -> String {
    generate_wasm_module_with_options(module, CompileOptions::default())
}

/// Generate WASM module from IR with explicit compile options (ABI target selection).
pub fn generate_wasm_module_with_options(module: &IRModule, options: CompileOptions) -> String {
    generate_wasm_module_with_options_result(module, options).expect("WASM codegen failed")
}

/// Result-returning WASM codegen (used for structured unsupported-feature diagnostics).
pub fn generate_wasm_module_with_options_result(
    module: &IRModule,
    options: CompileOptions,
) -> Result<String, crate::error::CompileError> {
    // ABI v1 binary marker emission is handled by the WASM-bytes assembly path
    // (see codegen::abi_marker + pipeline::assemble_wasm_bytes). WAT text output
    // never embeds the binary custom section. ABI v0 must emit no v1 marker.
    // (options is used for conservative typing/gating below)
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

    // Export memory, sized to hold the data section the allocator laid out
    // above. A data segment that runs past the declared minimum fails at
    // instantiation, so the minimum follows the layout rather than staying at
    // one page while the data grows beyond it.
    let memory_pages = allocator.offset.div_ceil(65536).max(1);
    wasm.push_str(&format!(
        "  (memory (export \"memory\") {memory_pages})\n\n"
    ));

    // Add data section if there are strings (comes after memory definition)
    let data_section = allocator.get_data_section();
    if !data_section.is_empty() {
        wasm.push_str(&data_section);
        wasm.push('\n');
    }

    // The heap starts where the static data ended, aligned up to the
    // allocator's own 4-byte granularity, so an allocation can never land on
    // top of a string literal and every handout stays aligned even when the
    // data section ends mid-word.
    //
    // Emitted unconditionally, not only when the module itself allocates: a
    // host builtin that returns text (`ai.generate` and friends) needs a block
    // too, and a module without arrays is exactly the module whose host string
    // used to be written at the end of memory with nothing coordinating. The
    // cost is one global and one function; the benefit is that every module
    // exports the same `__alloc` and every host has one code path.
    let heap_start = allocator.offset.div_ceil(4) * 4;
    wasm.push_str(&emit_allocator(heap_start));

    if module.functions.iter().any(|function| {
        function
            .instructions
            .iter()
            .any(|instruction| matches!(instruction, IRInstr::StringConcat))
    }) {
        wasm.push_str(emit_string_concat_helpers());
    }

    // Generate each function. Every function shares the module-level
    // allocator: the data section above was emitted from that one layout, so a
    // per-function allocator would restart at offset 0 and hand functions
    // pointers into the wrong string.
    for func in &module.functions {
        let param_types = if func.param_types.is_empty() {
            vec![crate::ir::IRValueType::I32; func.param_count]
        } else {
            func.param_types.clone()
        };
        let local_types = if func.local_types.is_empty() {
            vec![crate::ir::IRValueType::I32; func.local_count]
        } else {
            func.local_types.clone()
        };
        let generated = generate_function_typed(
            func.name.as_str(),
            &func.instructions,
            &allocator,
            func.param_count,
            func.local_count,
            &param_types,
            func.result_type,
            &local_types,
            options,
        )?;
        wasm.push_str(&generated);
        wasm.push('\n');
    }

    // Module footer
    wasm.push_str(")\n");

    Ok(wasm)
}

/// Collect all stdlib function calls from the module.
///
/// A `BTreeSet`, not a `HashSet`: this set *is* the import section, so its
/// iteration order is emitted straight into the WAT. The default `HashSet`
/// seeds per process, which made two compilations of one source disagree on
/// the order of the `(import ...)` lines - and with them on the imported
/// function indices in the binary - while the rest of the output stayed
/// byte-identical. Sorted order keeps the module reproducible across runs
/// without tying the imports to the traversal that discovered them.
fn collect_stdlib_imports(module: &IRModule) -> BTreeSet<String> {
    let mut imports = BTreeSet::new();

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

/// Generate WASM import declaration for a stdlib function.
///
/// Known symbols are rendered from canonical stdlib ABI metadata
/// (`compiler/src/stdlib.rs::KNOWN_CODEGEN_IMPORTS`), which includes fixed
/// source-callable imports, variant options (print/println), internal compiler
/// imports (string_eq), and legacy codegen-known entries that are not
/// source-reachable (web3.verify). The fallback is preserved for compatibility
/// with any pre-existing unknown symbol behavior, but tests assert no drift.
fn wasm_val_type(ty: crate::ir::IRValueType) -> &'static str {
    match ty {
        crate::ir::IRValueType::I32 => "i32",
        crate::ir::IRValueType::I64 => "i64",
    }
}

fn generate_import(func_name: &str) -> String {
    if let Some(k) = crate::stdlib::known_codegen_import(func_name) {
        return crate::stdlib::format_wasm_import(&k.decl);
    }

    // Default: function with one i32 parameter (compatibility fallback; must not
    // be hit by known stdlib/codegen symbols).
    format!(
        "  (import \"env\" \"{}\" (func ${} (param i32)))\n",
        func_name, func_name
    )
}

/// Generate a single function in WASM
pub fn generate_function(
    name: &str,
    instrs: &[IRInstr],
    allocator: &MemoryAllocator,
    param_count: usize, // STEP 46: Number of parameters
    local_count: usize,
) -> String {
    let param_types = vec![crate::ir::IRValueType::I32; param_count];
    let local_types = vec![crate::ir::IRValueType::I32; local_count];
    generate_function_typed(
        name,
        instrs,
        allocator,
        param_count,
        local_count,
        &param_types,
        crate::ir::IRValueType::I32,
        &local_types,
        CompileOptions::default(),
    )
    .expect("legacy i32 function signature should be valid")
}

#[allow(clippy::too_many_arguments)]
pub fn generate_function_typed(
    name: &str,
    instrs: &[IRInstr],
    allocator: &MemoryAllocator,
    param_count: usize,
    local_count: usize,
    param_types: &[crate::ir::IRValueType],
    result_type: crate::ir::IRValueType,
    local_types: &[crate::ir::IRValueType],
    options: CompileOptions,
) -> Result<String, crate::error::CompileError> {
    if param_types.len() != param_count {
        return Err(crate::error::CompileError::new(
            crate::error::ErrorKind::Other,
            &format!(
                "internal codegen error: param type metadata length mismatch for '{}'",
                name
            ),
            None,
            0,
            0,
        )
        .with_code("AX-CG-0001")
        .with_stage(crate::error::DiagnosticStage::Codegen));
    }
    if local_types.len() != local_count {
        return Err(crate::error::CompileError::new(
            crate::error::ErrorKind::Other,
            &format!(
                "internal codegen error: local type metadata length mismatch for '{}'",
                name
            ),
            None,
            0,
            0,
        )
        .with_code("AX-CG-0001")
        .with_stage(crate::error::DiagnosticStage::Codegen));
    }
    if local_count < param_count {
        return Err(crate::error::CompileError::new(
            crate::error::ErrorKind::Other,
            &format!(
                "internal codegen error: local_count < param_count for '{}'",
                name
            ),
            None,
            0,
            0,
        )
        .with_code("AX-CG-0001")
        .with_stage(crate::error::DiagnosticStage::Codegen));
    }
    if local_types
        .iter()
        .take(param_count)
        .copied()
        .collect::<Vec<_>>()
        != param_types.to_vec()
    {
        return Err(crate::error::CompileError::new(
            crate::error::ErrorKind::Other,
            &format!(
                "internal codegen error: param/local slot type metadata mismatch for '{}'",
                name
            ),
            None,
            0,
            0,
        )
        .with_code("AX-CG-0001")
        .with_stage(crate::error::DiagnosticStage::Codegen));
    }

    let has_i64 = param_types.iter().any(|t| t.is_i64())
        || result_type.is_i64()
        || local_types.iter().any(|t| t.is_i64());
    // ABI v0 must not emit i64/U64 execution.
    // (This is a safety net; typechecker/lowering should reject unsupported U64 usage.)
    if has_i64 && options.abi_target != crate::abi::AbiTarget::V1 {
        return Err(crate::error::CompileError::new(
            crate::error::ErrorKind::TypeError,
            &format!(
                "I64/U64 typed WASM codegen requires explicit ABI v1 target for function '{}'",
                name
            ),
            None,
            0,
            0,
        )
        .with_code("AX-CG-0201")
        .with_stage(crate::error::DiagnosticStage::Codegen)
        .help("Select ABI v1 explicitly for the supported U64 subset; ABI v0 remains i32-only."));
    }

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

    // Add parameters
    for ty in param_types.iter() {
        func_def.push_str(&format!(" (param {})", wasm_val_type(*ty)));
    }

    // Add result type
    func_def.push_str(&format!(" (result {})\n", wasm_val_type(result_type)));

    // STEP 46: Declare non-parameter local variables
    // In WASM, parameters are already declared, so we only need to declare
    // locals that are NOT parameters
    let non_param_locals = local_count.saturating_sub(param_count);
    if non_param_locals > 0 {
        func_def.push_str("    (local");
        for ty in local_types.iter().skip(param_count) {
            func_def.push(' ');
            func_def.push_str(wasm_val_type(*ty));
        }
        func_def.push_str(")\n");
    }

    // Generate function body
    let body = generate_body(instrs, allocator, scratch)?;
    func_def.push_str(&body);

    // Function close
    func_def.push_str("  )\n");

    // Export function (use original name for export)
    func_def.push_str(&format!(
        "  (export \"{}\" (func ${}))\n",
        name, wasm_func_name
    ));

    Ok(func_def)
}

/// Push the bounds check an element access runs before it touches memory.
///
/// Both halves are checked, and both are checked before the element address is
/// even computed, so a rejected index never reaches an `i32.load` or an
/// `i32.store` - the trap is the whole of the failure.
///
/// The trap is `unreachable`, deliberately. A host import would need every
/// runtime - the two Node ones, the playground, the CLI's runner, and the test
/// harness - to provide a matching symbol, and a module that loaded without one
/// would fail at instantiation rather than at the access. `unreachable` is a
/// core instruction, so the check costs nothing outside the module and the
/// program traps wherever it runs.
///
/// **Re-examined for Task 16, and left alone.** The question was whether an
/// informative message is reachable without changing the host ABI, since
/// `RuntimeError: unreachable` tells a reader nothing about which access
/// failed. Two findings:
///
/// * A *fixed* message would not change the ABI - `env.panic (param i32)`
///   already exists and all four hosts plus every test harness provide it
///   unconditionally, so `call $panic; <msg>; unreachable` names an existing
///   symbol and `host_abi.rs`'s `codegen_imports()` set is unchanged. What it
///   would change is the coupling: `env.panic` stops being an import needed
///   only by programs that call `panic()` and becomes one every program with an
///   array access must have, at instantiation, everywhere. That is the failure
///   mode this comment chose to avoid, and it is a change to the load surface
///   rather than to a message.
/// * A message that names the *index* or the *length* - the part with actual
///   debugging value - cannot be had without either a new host import of a
///   different signature (`env.bounds_error(index, len)`), which is an ABI
///   change every host would have to match, or an in-module itoa: there is no
///   integer-to-text routine anywhere in codegen, and writing one into a path
///   every element access runs is a substantial mechanism, not a message swap.
///
/// So the informative version needs an ABI change or a new mechanism, and the
/// ABI-safe version needs a coupling change across four hosts. Both are larger
/// than "add a message" and neither is settled here.
///
/// `len` is the length word `NewArray` wrote at `base`, read here rather than
/// carried alongside the pointer: the header is already on the path of every
/// element address, so there is nothing to keep in sync.
///
/// The order of the two checks is load-bearing. The length comparison is
/// signed, and a negative index signed-compares as *less* than any length - so
/// without the first check `a[-1]` would sail past the second one and read the
/// array's own header. The two are separate because they are separate mistakes:
/// "negative" and "one past the end" should each be refused in their own line,
/// where a reader can see which one fired.
fn push_bounds_check(body: &mut String, base: usize, index: usize) {
    body.push_str("    ;; bounds check: a negative index is never in range\n");
    body.push_str(&format!("    local.get {index}\n"));
    body.push_str("    i32.const 0\n");
    body.push_str("    i32.lt_s\n");
    body.push_str("    if\n");
    body.push_str("      unreachable\n");
    body.push_str("    end\n");
    body.push_str("    ;; bounds check: index < len, so index == len is refused too\n");
    body.push_str(&format!("    local.get {index}\n"));
    body.push_str(&format!("    local.get {base}\n"));
    body.push_str("    i32.load offset=0\n");
    body.push_str("    i32.ge_s\n");
    body.push_str("    if\n");
    body.push_str("      unreachable\n");
    body.push_str("    end\n");
}

/// Generate function body from IR instructions
fn generate_body(
    instrs: &[IRInstr],
    allocator: &MemoryAllocator,
    scratch: usize,
) -> Result<String, crate::error::CompileError> {
    let (base, index, value, dup, len) =
        (scratch, scratch + 1, scratch + 2, scratch + 3, scratch + 4);
    let mut body = String::new();

    for instr in instrs {
        match instr {
            // Constants
            IRInstr::LoadConstInt(n) => {
                body.push_str(&format!("    i32.const {}\n", n));
            }
            IRInstr::LoadConstU64(n) => {
                // Emit as a decimal WAT i64 literal. For values > i64::MAX this uses
                // two's-complement signed spelling so the 64-bit pattern is preserved.
                let lit = if *n > i64::MAX as u64 {
                    format!("-{}", (u64::MAX - *n + 1) as u128)
                } else {
                    (*n).to_string()
                };
                body.push_str(&format!("    i64.const {}\n", lit));
            }
            IRInstr::LoadConstFloat(f) => {
                body.push_str(&format!("    f32.const {}\n", f));
            }
            IRInstr::LoadConstBool(b) => {
                let value = if *b { 1 } else { 0 };
                body.push_str(&format!("    i32.const {}\n", value));
            }
            IRInstr::LoadConstString(s) => {
                // One value, not two. A literal is stored NUL-terminated, so the
                // pointer alone is the whole string — see `MemoryAllocator`.
                //
                // It used to push the pointer and the length, and every place a
                // literal was stored in a single slot therefore kept one half of it
                // and left the other on the operand stack for the next operation to
                // pick up. `Type::HostString` existed because a host-returned string
                // is a lone pointer and a literal is a pair; there is no pair now.
                if let Some(&(ptr, _len)) = allocator.strings.get(s) {
                    body.push_str(&format!(
                        "    i32.const {}  ;; ptr to \"{}\", NUL-terminated\n",
                        ptr,
                        escape_string(s)
                    ));
                } else {
                    // Fallback: string not in allocator (shouldn't happen)
                    body.push_str(&format!(
                        "    i32.const 0  ;; string not found: {}\n",
                        escape_string(s)
                    ));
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
            IRInstr::StringConcat => {
                body.push_str("    call $__astrixa$internal$str_concat\n");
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
            // Arithmetic (u64 unsigned/wrapping where applicable)
            IRInstr::AddU64 => {
                body.push_str("    i64.add\n");
            }
            IRInstr::SubU64 => {
                body.push_str("    i64.sub\n");
            }
            IRInstr::MulU64 => {
                body.push_str("    i64.mul\n");
            }
            IRInstr::DivU64 => {
                body.push_str("    i64.div_u\n");
            }
            IRInstr::RemU64 => {
                body.push_str("    i64.rem_u\n");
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
            // Comparison (u64 unsigned) -> i32 bool result
            IRInstr::EqU64 => {
                body.push_str("    i64.eq\n");
            }
            IRInstr::NeU64 => {
                body.push_str("    i64.ne\n");
            }
            IRInstr::LtU64 => {
                body.push_str("    i64.lt_u\n");
            }
            IRInstr::LeU64 => {
                body.push_str("    i64.le_u\n");
            }
            IRInstr::GtU64 => {
                body.push_str("    i64.gt_u\n");
            }
            IRInstr::GeU64 => {
                body.push_str("    i64.ge_u\n");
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
            IRInstr::Call {
                name,
                param_types,
                result_type: _,
                arg_types,
            } => {
                if param_types.len() != arg_types.len()
                    || param_types
                        .iter()
                        .zip(arg_types.iter())
                        .any(|(p, a)| p != a)
                {
                    return Err(crate::error::CompileError::new(
                        crate::error::ErrorKind::TypeError,
                        &format!("internal typed call metadata mismatch for '{}'", name),
                        None,
                        0,
                        0,
                    )
                    .with_code("AX-CG-0300")
                    .with_stage(crate::error::DiagnosticStage::Codegen));
                }
                // I64 call signatures are supported in this vertical slice.
                let wasm_func_name = name.replace('.', "_");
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
                //
                // The check comes after the three are in their locals and before
                // the address exists, which is the only order that proves a
                // rejected index never wrote anything: there is no address yet
                // for it to have written to.
                body.push_str(&format!("    local.set {value}\n"));
                body.push_str(&format!("    local.set {index}\n"));
                body.push_str(&format!("    local.set {base}\n"));
                push_bounds_check(&mut body, base, index);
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
                // base, index -> value, index on top
                //
                // Same order as the store: the index and base go through the
                // scratch locals so the check can read the length from `base`
                // and the index beside it, and the address is computed only
                // once both have passed. Lowering reserves those locals for a
                // function that merely *reads* an element too - without that a
                // read-only function had no scratch at all and these indices
                // would have pointed at its own variables.
                body.push_str(&format!("    local.set {index}\n"));
                body.push_str(&format!("    local.set {base}\n"));
                push_bounds_check(&mut body, base, index);
                body.push_str(&format!("    local.get {base}\n"));
                body.push_str(&format!("    local.get {index}\n"));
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

    Ok(body)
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
        func.add_instruction(IRInstr::CallStd("print_text".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);

        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        assert!(wasm.contains("(import \"env\" \"print_text\" (func $print_text (param i32))"));
        assert!(wasm.contains("call $print_text"));
        assert!(wasm.contains("(memory (export \"memory\")"));
    }

    #[test]
    fn test_string_constant() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());

        // print("Hello ASTRIXA")
        func.add_instruction(IRInstr::LoadConstString("Hello ASTRIXA".to_string()));
        func.add_instruction(IRInstr::CallStd("print_text".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);

        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        // Should have data section with the string
        assert!(wasm.contains("(data"));
        assert!(wasm.contains("Hello ASTRIXA"));
        // Should have memory export
        assert!(wasm.contains("(memory (export \"memory\")"));
        assert!(wasm.contains("(import \"env\" \"print_text\""));
    }

    #[test]
    fn memory_is_sized_to_hold_the_data_section() {
        use crate::ir::{IRFunction, IRModule};

        // A data segment past the declared minimum fails instantiation, so the
        // minimum has to follow the layout the allocator produced: one page is
        // 65536 bytes, and `allocate_string` counts one of those for the
        // terminator, so 65535 text bytes is exactly one page and one byte more
        // needs two.
        let wat_for = |text_len: usize| {
            let mut module = IRModule::new();
            let mut func = IRFunction::new("main".to_string());
            func.add_instruction(IRInstr::LoadConstString("x".repeat(text_len)));
            func.add_instruction(IRInstr::Return);
            module.add_function(func);
            generate_wasm_module(&module)
        };

        assert!(
            wat_for(0).contains("(memory (export \"memory\") 1)"),
            "no text at all still declares the one-page minimum"
        );
        assert!(
            wat_for(65535).contains("(memory (export \"memory\") 1)"),
            "65535 bytes plus the terminator is exactly one page"
        );
        assert!(
            wat_for(65536).contains("(memory (export \"memory\") 2)"),
            "one byte past a page declares a second page"
        );
    }

    #[test]
    fn test_multiple_stdlib_calls() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());

        // print("Hello") print("World")
        func.add_instruction(IRInstr::LoadConstString("Hello".to_string()));
        func.add_instruction(IRInstr::CallStd("print_text".to_string()));
        func.add_instruction(IRInstr::LoadConstString("World".to_string()));
        func.add_instruction(IRInstr::CallStd("print_text".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);

        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        assert!(wasm.contains("(import \"env\" \"print_text\""));
        // Should have data for both strings
        assert!(wasm.contains("Hello"));
        assert!(wasm.contains("World"));
    }

    /// The invariant RFC 0009 rests on: a literal's address alone is a complete
    /// string.
    ///
    /// Everything else in the change follows from these two properties — the data
    /// segment terminates each literal, and `LoadConstString` leaves one value on
    /// the stack. If either regressed, text would silently go back to being two
    /// values in a one-slot world, and the failure would be a wrong answer rather
    /// than an error.
    #[test]
    fn a_literal_is_stored_nul_terminated() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());
        func.add_instruction(IRInstr::LoadConstString("one".to_string()));
        func.add_instruction(IRInstr::CallStd("print_text".to_string()));
        func.add_instruction(IRInstr::LoadConstString("two".to_string()));
        func.add_instruction(IRInstr::CallStd("print_text".to_string()));
        func.add_instruction(IRInstr::LoadConstInt(0));
        func.add_instruction(IRInstr::Return);
        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        // Two literals, and the second starts past the first one's terminator. The
        // addresses 0 and 4 are the check: before RFC 0009 they were 0 and 3, with
        // nothing between them, so a pointer did not say where its text ended.
        assert!(
            wasm.contains("(data (i32.const 0) \"one\\00\")"),
            "the first literal should be terminated:\n{wasm}"
        );
        assert!(
            wasm.contains("(data (i32.const 4) \"two\\00\")"),
            "the second literal should start after the first one's terminator:\n{wasm}"
        );
    }

    #[test]
    fn a_literal_leaves_one_value_on_the_stack() {
        use crate::ir::{IRFunction, IRModule};

        let mut module = IRModule::new();
        let mut func = IRFunction::new("main".to_string());
        func.add_instruction(IRInstr::LoadConstString("hello".to_string()));
        func.add_instruction(IRInstr::Return);
        module.add_function(func);

        let wasm = generate_wasm_module(&module);

        // Counted inside the function body only. `i32.const` also appears in the
        // data segment, and counting the whole module would measure the literals
        // rather than what the body pushes.
        let body = wasm
            .split("(func $main")
            .nth(1)
            .expect("the module should have a $main")
            .split("(export")
            .next()
            .expect("the body should end before the export");

        assert_eq!(
            body.matches("i32.const").count(),
            1,
            "a literal should push exactly one value:\n{body}"
        );
        assert!(
            !body.contains(";; len"),
            "a literal should not push a length any more:\n{body}"
        );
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
