/// ASTRIXA Intermediate Representation (IR)
///
/// The IR is a simplified, linear representation of the program that is:
/// - Easy to analyze
/// - Easy to optimize
/// - Easy to target multiple backends (WASM, native, bytecode)
///
/// Design principles:
/// - Stack-based (easy to translate to bytecode/WASM)
/// - Explicit operations (no hidden conversions)
/// - Type-erased (types are checked before lowering)

#[derive(Debug, Clone, PartialEq)]
pub enum IRInstr {
    // Constants
    LoadConstInt(i64),
    LoadConstFloat(f64),
    LoadConstBool(bool),
    LoadConstString(String),

    // Variables
    LoadVar(String),  // Load variable by name (legacy)
    StoreVar(String), // Store variable by name (legacy)
    LoadLocal(u32),   // Load from local slot (new for Step 42)
    StoreLocal(u32),  // Store to local slot (new for Step 42)

    // Arithmetic
    Add,
    Sub,
    Mul,
    Div,
    Mod,

    // Comparison
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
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
    Call(String, usize), // Function name, arg count
    CallStd(String),     // Call standard library function (runtime-provided)
    CallAI(String),      // STEP 52: Call AI function (runtime-provided AI)
    CallWeb3(String),    // STEP 53: Call Web3 function (runtime-provided Web3)
    CallFS(String),      // STEP 54: Call file system function (runtime-provided FS)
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
}

#[derive(Debug, Clone)]
pub struct IRFunction {
    pub name: String,
    pub param_count: usize, // STEP 46: Number of parameters
    pub instructions: Vec<IRInstr>,
    pub local_count: usize, // Number of local variables
}

impl IRFunction {
    pub fn new(name: String) -> Self {
        Self {
            name,
            param_count: 0, // STEP 46: Initialize to 0
            instructions: Vec::new(),
            local_count: 0,
        }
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
