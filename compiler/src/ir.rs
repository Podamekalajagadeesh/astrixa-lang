//! ASTRIXA Intermediate Representation (IR)
//!
//! The IR is a simplified, linear representation of the program that is:
//! - Easy to analyze
//! - Easy to optimize
//! - Easy to target multiple backends (WASM, native, bytecode)
//!
//! Design principles:
//! - Stack-based (easy to translate to bytecode/WASM)
//! - Explicit operations (no hidden conversions)
//! - Mostly type-erased ops; slot/signature value types are carried as metadata
//!   for ABI/lowering/codegen validation (all existing ABI v0 paths remain i32).

/// Minimal IR value type metadata (ABI/lowering/codegen boundary).
/// Existing ABI v0 execution remains i32-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IRValueType {
    I32,
    I64,
}

impl IRValueType {
    pub fn is_i32(self) -> bool {
        matches!(self, IRValueType::I32)
    }
    pub fn is_i64(self) -> bool {
        matches!(self, IRValueType::I64)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum IRInstr {
    // Constants
    LoadConstInt(i64),
    LoadConstU64(u64),
    LoadConstFloat(f64),
    LoadConstBool(bool),
    LoadConstString(String),

    // Variables
    LoadVar(String),  // Load variable by name (legacy)
    StoreVar(String), // Store variable by name (legacy)
    LoadLocal(u32),   // Load from local slot (new for Step 42)
    StoreLocal(u32),  // Store to local slot (new for Step 42)

    // Arithmetic (i32)
    Add,
    /// Two NUL-terminated string pointers -> a newly allocated string pointer.
    StringConcat,
    Sub,
    Mul,
    Div,
    Mod,
    // Arithmetic (u64/i64 bit-pattern; unsigned semantics where applicable)
    AddU64,
    SubU64,
    MulU64,
    DivU64,
    RemU64,

    // Comparison (i32 / existing)
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    // Comparison (u64 unsigned)
    EqU64,
    NeU64,
    LtU64,
    LeU64,
    GtU64,
    GeU64,
    /// `== 0` on the value left on the stack, yielding 1 or 0.
    ///
    /// Needed where a host call already reports a boolean as 1/0 and the source
    /// needs its negation, which is how `a != b` is built on `string_eq`.
    EqZero,

    // Logical
    And,
    Or,
    Not,

    // Structured control flow.
    //
    // WASM `br` takes a *relative label depth*, not an absolute instruction
    // index, so the older flat "jump to instruction N" encoding
    // (`Jump`/`JumpIfFalse` below) cannot be translated directly. Instead
    // lowering emits matching `block`/`if`/`loop` constructs and records the
    // relative depth explicitly, which codegen can emit verbatim.
    BlockStart,       // `block`      - a branchable region
    BlockEnd,         // `end` of block
    IfStart,          // `if`         - pops an i32 condition
    ElseStart,        // `else`
    IfEnd,            // `end` of if/else
    LoopStart,        // `block` + `loop`; the block is the break target
    LoopEnd,          // `end` of loop, then `end` of the enclosing block
    Br(usize),        // `br` to a relative label depth
    BrIfFalse(usize), // pops an i32; `br_if` to a relative label depth

    // Absolute-index control flow.
    //
    // Retained only so that pre-existing optimizations and any third-party
    // IR construction keep compiling. Lowering no longer emits these; nothing
    // in the compiler can currently lower them to correct WASM, because a
    // forward branch whose target opens a construct *after* the branch point
    // has no enclosing label to target.
    Jump(usize),
    JumpIfFalse(usize),
    Call {
        name: String,
        /// Ordered expected parameter value types (resolved signature).
        param_types: Vec<IRValueType>,
        /// Ordered actual argument value types at call site.
        arg_types: Vec<IRValueType>,
        /// Expected return value type (resolved signature).
        result_type: IRValueType,
    },
    CallStd(String),  // Call standard library function (runtime-provided)
    CallAI(String),   // STEP 52: Call AI function (runtime-provided AI)
    CallWeb3(String), // STEP 53: Call Web3 function (runtime-provided Web3)
    CallFS(String),   // STEP 54: Call file system function (runtime-provided FS)
    Return,
    Panic, // STEP 48: Panic - abort execution with error

    // Stack manipulation
    Pop,
    Dup, // Duplicate top of stack

    // Special
    Nop, // No operation

    // Arrays
    //
    // An array is a pointer to a header in linear memory: a length word
    // followed by the elements. `NewArray` pops a count and pushes the address
    // of a fresh header; the element accesses take that address.
    NewArray,
    /// value, index, base -> ()
    StoreElem,
    /// index, base -> value
    LoadElem,
    /// base -> length
    ArrayLen,

    // Records
    //
    // A record is a block of one i32 per field, allocated by the same bump
    // allocator arrays use, and a record value is the address of its first
    // field. There is no length word and no header, so the offsets below are
    // plain byte offsets from the base and are fixed at compile time.
    //
    // Construction is split rather than being one instruction that takes every
    // value: `NewRecord` allocates and leaves the address, and the stores are
    // separate `StoreField`s. A single instruction taking all the field values
    // would have to pop them into scratch locals, and there are five of those
    // whatever the record's size - so a six-field record would not fit. This way
    // the values are stored one at a time and the only limit is a temp local for
    // the address.
    //
    // `NewRecord` takes nothing off the stack: the arity is in the instruction
    // and the size is computed from it, so nothing is left underneath the address
    // it returns.
    NewRecord {
        /// The record's declared name, carried so the IR can be read back against
        /// the source. A field offset is resolved from the declaration, so nothing
        /// downstream needs this.
        name: String,
        /// How many fields, and so how many slots: the size of the allocation.
        arity: u32,
    },
    /// base -> value
    LoadField {
        /// Byte offset from the base, four times the field's position.
        offset: u32,
    },
    /// base, value -> ()
    StoreField {
        offset: u32,
    },
}

#[derive(Debug, Clone)]
pub struct IRFunction {
    pub name: String,
    pub param_count: usize, // STEP 46: Number of parameters
    pub instructions: Vec<IRInstr>,
    pub local_count: usize, // Number of local variables
    /// Explicit value types for params in order. Defaults to all-i32 for existing paths.
    pub param_types: Vec<IRValueType>,
    /// Explicit function result type. Defaults to i32 for existing ABI v0 behavior.
    pub result_type: IRValueType,
    /// Explicit type for every local slot index (params + locals + temps + scratch).
    /// Defaults to all-i32 for existing paths.
    pub local_types: Vec<IRValueType>,
}

impl IRFunction {
    pub fn new(name: String) -> Self {
        Self {
            name,
            param_count: 0, // STEP 46: Initialize to 0
            instructions: Vec::new(),
            local_count: 0,
            param_types: Vec::new(),
            result_type: IRValueType::I32,
            local_types: Vec::new(),
        }
    }

    /// Backward-compatible constructor used by existing code/tests that only
    /// provide i32 counts. Slot/signature metadata defaults to i32.
    pub fn new_i32(name: String, param_count: usize, local_count: usize) -> Self {
        let mut f = Self::new(name);
        f.param_count = param_count;
        f.local_count = local_count;
        f.param_types = vec![IRValueType::I32; param_count];
        f.result_type = IRValueType::I32;
        f.local_types = vec![IRValueType::I32; local_count];
        f
    }

    pub fn add_instruction(&mut self, instr: IRInstr) {
        self.instructions.push(instr);
    }
}

#[derive(Debug, Clone)]
pub struct IRModule {
    pub functions: Vec<IRFunction>,
}

impl IRModule {
    pub fn new() -> Self {
        Self {
            functions: Vec::new(),
        }
    }

    pub fn add_function(&mut self, function: IRFunction) {
        self.functions.push(function);
    }

    pub fn find_function(&self, name: &str) -> Option<&IRFunction> {
        self.functions.iter().find(|f| f.name == name)
    }
}

impl Default for IRModule {
    fn default() -> Self {
        Self::new()
    }
}
