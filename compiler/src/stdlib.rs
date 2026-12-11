//! ASTRIXA Standard Library Registry
//!
//! This module defines all built-in functions available in ASTRIXA.
//! These functions are provided by the runtime and compiled as WASM imports.
//!
//! Design principles:
//! - Minimal: Only essential functions
//! - Fast: Zero overhead (direct WASM imports)
//! - Explicit: Clear function names and purposes
//! - Web3-ready: Includes crypto functions for blockchain
//! - WASM-friendly: All signatures compatible with WASM types

/// Standard library function category
#[derive(Debug, Clone, PartialEq)]
pub enum StdlibCategory {
    Core,       // Essential I/O: print, input, len, exit
    Math,       // Math operations: abs, pow, sqrt, rand
    Time,       // Time functions: time, sleep
    Crypto,     // Web3 crypto: hash, keccak, sha256
    String,     // String operations: len, concat, substr
    FileSystem, // File operations: fs.read, fs.write, fs.delete
    AI,         // STEP 52: AI-native functions: generate, embed, classify
    Web3,       // STEP 53: Web3-native functions: wallet, sign, balance, send
}

/// Standard library function signature
#[derive(Debug, Clone)]
pub struct StdlibFunction {
    pub name: &'static str,
    pub category: StdlibCategory,
    pub description: &'static str,
    /// Arguments as written in source, which is not the number of machine
    /// parameters the import is declared with.
    ///
    /// A builtin's import can be declared with more parameters than the call
    /// site has arguments: `web3.sign` is imported with two machine parameters
    /// and called with one. Counting those would demand four arguments at the
    /// call site and reject every correct call, so this is the source-level
    /// count and nothing else.
    pub param_count: usize,
    pub return_type: &'static str,
}

/// Every registered builtin's name, qualified where it is qualified.
///
/// The registry is public and its entries are, so this is a convenience rather
/// than a necessity — but "what functions does this language have?" is a question
/// with more than one caller: the compiler tests check the VS Code grammar's
/// builtin list against it, and `astrixa templates` could print it. Reaching into
/// `STDLIB_FUNCTIONS` directly from a test is fine until it is needed in two
/// places.
pub fn all_names() -> impl Iterator<Item = &'static str> {
    STDLIB_FUNCTIONS.iter().map(|f| f.name)
}

/// The declared arity of a builtin, in source-level arguments.
///
/// `None` for a name that is not a registered builtin. The type checker uses this
/// to reject a call with the wrong number of arguments; see [`StdlibFunction`]
/// for why the count is not the import's machine parameter count.
pub fn builtin_arity(name: &str) -> Option<usize> {
    get_stdlib_info(name).map(|f| f.param_count)
}

/// What a builtin accepts at one argument position.
///
/// `STDLIB_FUNCTIONS` records how many arguments a builtin takes and what it
/// returns, and nothing about what it accepts — so this is the other half, for
/// the positions where the answer is unambiguous. It sits beside
/// [`is_string_param_builtin`] rather than inside it: those three walk `print`,
/// `println` and `panic`, which accept a *choice* of types because lowering picks
/// the host import from the argument's type, while these accept one kind.
///
/// A builtin whose argument type is genuinely open is absent rather than guessed
/// at, because a guessed check is a way to reject correct programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    Int,
    Text,
    /// `len`: text is counted to its NUL terminator, an array is read at its
    /// length word. Nothing else has a length this builtin can read.
    TextOrArray,
}

impl ArgKind {
    /// How this kind reads in a diagnostic.
    pub fn describe(self) -> &'static str {
        match self {
            ArgKind::Int => "an integer",
            ArgKind::Text => "text",
            ArgKind::TextOrArray => "text, bytes, or an array",
        }
    }

    /// Whether a value of `ty` may be passed for this kind.
    ///
    /// `Type::Unknown` is not a disagreement here: it means a different error was
    /// already reported for the expression, and a second one about its type would
    /// say nothing about the builtin.
    pub fn accepts(self, ty: &crate::types::Type) -> bool {
        match self {
            ArgKind::Int => *ty == crate::types::Type::Int,
            ArgKind::Text => ty.is_text(),
            ArgKind::TextOrArray => ty.is_text() || ty.is_array() || *ty == crate::types::Type::Bytes,
        }
    }
}

/// What a builtin accepts at `index`, or `None` when nothing is declared.
///
/// Keyed by name and position rather than carried on [`StdlibFunction`] because
/// only some positions of some builtins are pinned, and a field most entries
/// would leave empty is a field the next entry forgets to fill in.
///
/// The names here were checked against the calls in this repository before they
/// were written down — every `hash`, `sha256`, `ai.*`, `fs.*` and `web3.*` call
/// in `tests/`, `examples/`, `stdlib/` and `docs/` passes what its row below
/// expects — so the check refuses nothing that is currently written.
pub fn builtin_arg_kind(name: &str, index: usize) -> Option<ArgKind> {
    use ArgKind::*;
    match (name, index) {
        // Length: text to its terminator, or an array's length word.
        ("len", 0) => Some(TextOrArray),
        // Numbers, in the positions where the arithmetic or the exit status is.
        ("abs", 0) | ("sqrt", 0) | ("sleep", 0) | ("rand", 0) | ("exit", 0) => Some(Int),
        ("pow", 0 | 1) | ("min", 0 | 1) | ("max", 0 | 1) => Some(Int),
        // Text, because it is hashed, read, written, sent, or handed to a model.
        ("hash", 0) | ("keccak", 0) | ("sha256", 0) => Some(Text),
        ("ai.generate", 0) | ("ai.embed", 0) | ("ai.classify", 0) => Some(Text),
        ("fs.read", 0) | ("fs.delete", 0) | ("fs.write", 0 | 1) => Some(Text),
        ("web3.sign", 0) | ("web3.keccak", 0) | ("web3.balance", 0) | ("web3.send", 0) => {
            Some(Text)
        }
        // storage hooks are MVP numeric-slot based; typechecker special-cases these.
        ("storage_get", 0) => Some(Int),
        ("storage_set", 0) => Some(Int),
        ("storage_set", 1) => Some(Int),
        ("storage_map_get", 0) => Some(Int),
        ("storage_map_get", 1) => Some(Int),
        ("storage_map_set", 0) => Some(Int),
        ("storage_map_set", 1) => Some(Int),
        ("storage_map_set", 2) => Some(Int),
        // Contract guard / gas hooks
        ("require", 0) => Some(Int),
        ("require", 1) => Some(Text),
        ("assert", 0) => Some(Int),
        ("revert", 0) => Some(Text),
        ("gas_charge", 0) => Some(Int),
        // emit arg is checked specially (must be event record)
        
        // `print`/`println`/`panic` are walked by `is_string_param_builtin`,
        // and `time`/`input`/`web3.wallet` take no arguments at all.
        _ => None,
    }
}

/// A builtin that is registered and callable-looking but cannot be called, and
/// why.
///
/// `web3.verify` is the case, and **the reason it is refused changed in RFC 0009
/// while the message did not** — which is worth recording, because for a while
/// this function told users something that had stopped being true.
///
/// It used to be refused for a calling-convention reason. A message and a
/// signature are both strings, a string *literal* pushed a `(ptr, len)` pair and a
/// host-returned string pushed a single NUL-terminated pointer, and no single
/// import signature accepted both. `web3.verify("hello", sig)` pushed three values
/// against a four-parameter import and `web3.verify(sig, sig)` pushed two, so
/// neither module assembled. The registry records a `param_count` of 2 and
/// something reads it, so the call passed the arity check and then failed at the
/// assembler — a valid-looking program producing an unloadable module, which is
/// the shape of failure this compiler has been removing one at a time. Refusing it
/// at the type checker named the cause.
///
/// RFC 0009 removed that cause: a literal is stored NUL-terminated, so both are
/// one pointer and two parameters accept either. The refusal stands, and it now has
/// a different and better reason — **verifying a signature is secp256k1
/// `ecrecover`, and JSON-RPC does not expose it.** `personal_sign` signs; nothing
/// verifies. So there is no host call to make, and the honest message is that
/// rather than a representation that no longer exists.
///
/// The compiler cannot know whether a future runtime grows the primitive, so the
/// refusal is a decision about what exists now, and the message says so.
pub fn uncallable_builtin(name: &str) -> Option<&'static str> {
    match name {
        "web3.verify" => Some(
            "verifying a signature is secp256k1 ecrecover, and JSON-RPC does not expose \
             it: `personal_sign` signs a message and nothing verifies one. The two \
             arguments would pass through fine - a string is one pointer on both sides \
             since RFC 0009 - so the blocker is the missing primitive, not the calling \
             convention. Until a runtime provides ecrecover, 'web3.verify' cannot be \
             called",
        ),
        _ => None,
    }
}

/// Check if a function name is a standard library function
pub fn is_stdlib(name: &str) -> bool {
    STDLIB_FUNCTIONS.iter().any(|f| f.name == name)
}

/// Builtins whose argument may be text.
///
/// `print` and `println` reach the runtime as two imports — `print_text` for a
/// pointer to NUL-terminated bytes, `print_int` for one number — and which is
/// used follows from the argument's type, so a value that is neither has no
/// import to go through. `panic` takes text only: a message read at an address
/// that was not a pointer is a message about the wrong thing, so it is walked
/// here and allowed text and nothing else.
///
/// `STDLIB_FUNCTIONS` records arity but not parameter types, so this and
/// [`builtin_arg_kind`] are where the type checker finds out what a builtin
/// accepts.
pub fn is_string_param_builtin(name: &str) -> bool {
    matches!(name, "print" | "println" | "panic")
}

/// Check if a function is a filesystem function
pub fn is_fs_function(name: &str) -> bool {
    matches!(name, "fs.read" | "fs.write" | "fs.delete")
}

/// Whether a builtin hands back a string.
///
/// This existed to distinguish a host string from a literal, because a host string
/// was one pointer and a literal was a `(ptr, len)` pair, and the type checker had to
/// know which it had before it could pick an import. RFC 0009 made a literal
/// NUL-terminated, so both are one pointer and the question has no answer any more:
/// every text value is `Type::String`.
///
/// It is kept as a function rather than deleted at the call sites because the
/// registry's `return_type` field is still the single place that knows which
/// builtins return text, and `builtin_return_type` reads the same field. Deleting
/// this one would mean two of its callers asking the registry a slightly different
/// question, which is how the two drifted apart the first time.
pub fn returns_host_string(name: &str) -> bool {
    get_stdlib_info(name)
        .map(|f| f.return_type == "string")
        .unwrap_or(false)
}

/// The static type a stdlib builtin returns, read from the same registry field
/// `returns_host_string` uses.
///
/// Lowering needs this to choose a host import: `print` reaches the runtime as
/// `print_int` with one value or as `print_text` with a pointer to
/// NUL-terminated bytes, so `print(abs(x))` is only correct if `abs` is known to
/// return an int. Returning `Unknown` here used to make lowering fall back to
/// the two-value import and emit a module that failed validation with a bare
/// "type mismatch in call", which is a much worse way to learn that `print` was
/// handed a number.
///
/// A name that is not in the registry is a user function, and those are resolved
/// from the function signatures instead; `Unknown` here means "not a builtin".
pub fn builtin_return_type(name: &str) -> crate::types::Type {
    match get_stdlib_info(name).map(|f| f.return_type) {
        Some("int") => crate::types::Type::Int,
        // Every builtin declared as returning a string returns host memory, and
        // since RFC 0009 a literal is stored the same way, so there is one type
        // for both.
        Some("string") => crate::types::Type::String,
        // `void` builtins leave no value behind, and an unknown name is not a
        // builtin at all.
        _ => crate::types::Type::Unknown,
    }
}

/// STEP 52: Check if a function is an AI function
pub fn is_ai(name: &str) -> bool {
    matches!(name, "ai.generate" | "ai.embed" | "ai.classify")
}

/// STEP 53: Check if a function is a Web3 function
pub fn is_web3(name: &str) -> bool {
    matches!(
        name,
        "web3.wallet" | "web3.sign" | "web3.verify" | "web3.keccak" | "web3.balance" | "web3.send"
    )
}

/// Get information about a stdlib function
pub fn get_stdlib_info(name: &str) -> Option<&'static StdlibFunction> {
    STDLIB_FUNCTIONS.iter().find(|f| f.name == name)
}

/// Get all stdlib functions by category
pub fn get_by_category(category: StdlibCategory) -> Vec<&'static StdlibFunction> {
    STDLIB_FUNCTIONS
        .iter()
        .filter(|f| f.category == category)
        .collect()
}

/// Registry of all standard library functions
pub static STDLIB_FUNCTIONS: &[StdlibFunction] = &[
    // ==========================================
    // CORE FUNCTIONS (Always available)
    // ==========================================
    StdlibFunction {
        name: "print",
        category: StdlibCategory::Core,
        description: "Print a value to stdout (no newline)",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "println",
        category: StdlibCategory::Core,
        description: "Print a value to stdout with newline",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "input",
        category: StdlibCategory::Core,
        description: "Read a line from stdin",
        param_count: 0,
        return_type: "string",
    },
    StdlibFunction {
        name: "len",
        category: StdlibCategory::Core,
        description: "Get length of a string or array",
        param_count: 1,
        return_type: "int",
    },
    // `panic` was reachable as an AST builtin and listed by
    // `is_string_param_builtin`, but absent here. That is harmless while nothing
    // consults the registry to decide whether a name exists, and stops being
    // harmless the moment something does - which is how it would be missed.
    StdlibFunction {
        name: "panic",
        category: StdlibCategory::Core,
        description: "Abort with a message",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "require",
        category: StdlibCategory::Core,
        description: "Abort if condition is false (contract guard); optional message",
        param_count: 2,
        return_type: "void",
    },
    StdlibFunction {
        name: "assert",
        category: StdlibCategory::Core,
        description: "Abort if condition is false (contract guard alias)",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "revert",
        category: StdlibCategory::Core,
        description: "Abort execution (optional message)",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "emit",
        category: StdlibCategory::Core,
        description: "Emit a contract event/log (MVP no-op in WASM; ABI metadata only)",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "storage_get",
        category: StdlibCategory::Web3,
        description: "Read a storage slot by key (Astrixcoin contract runtime hook)",
        param_count: 1,
        return_type: "int",
    },
    StdlibFunction {
        name: "storage_set",
        category: StdlibCategory::Web3,
        description: "Write a storage slot by key/value (Astrixcoin contract runtime hook)",
        param_count: 2,
        return_type: "void",
    },
    StdlibFunction {
        name: "storage_map_get",
        category: StdlibCategory::Web3,
        description: "Read a map storage slot by map/key (Astrixcoin contract runtime hook)",
        param_count: 2,
        return_type: "int",
    },
    StdlibFunction {
        name: "storage_map_set",
        category: StdlibCategory::Web3,
        description: "Write a map storage slot by map/key/value (Astrixcoin contract runtime hook)",
        param_count: 3,
        return_type: "void",
    },
    StdlibFunction {
        name: "gas_left",
        category: StdlibCategory::Core,
        description: "Remaining gas units (Astrixcoin runtime hook; MVP host-provided)",
        param_count: 0,
        return_type: "int",
    },
    StdlibFunction {
        name: "gas_charge",
        category: StdlibCategory::Core,
        description: "Charge gas units (Astrixcoin runtime hook; MVP host-provided)",
        param_count: 1,
        return_type: "void",
    },
    StdlibFunction {
        name: "exit",
        category: StdlibCategory::Core,
        description: "Exit program with status code",
        param_count: 1,
        return_type: "void",
    },
    // ==========================================
    // MATH FUNCTIONS
    // ==========================================
    StdlibFunction {
        name: "abs",
        category: StdlibCategory::Math,
        description: "Absolute value of a number",
        param_count: 1,
        return_type: "int",
    },
    StdlibFunction {
        name: "pow",
        category: StdlibCategory::Math,
        description: "Raise base to exponent (base^exp)",
        param_count: 2,
        return_type: "int",
    },
    StdlibFunction {
        name: "sqrt",
        category: StdlibCategory::Math,
        description: "Square root of a number",
        param_count: 1,
        return_type: "int",
    },
    StdlibFunction {
        name: "min",
        category: StdlibCategory::Math,
        description: "Minimum of two numbers",
        param_count: 2,
        return_type: "int",
    },
    StdlibFunction {
        name: "max",
        category: StdlibCategory::Math,
        description: "Maximum of two numbers",
        param_count: 2,
        return_type: "int",
    },
    StdlibFunction {
        name: "rand",
        category: StdlibCategory::Math,
        description: "Random integer in range [0, max)",
        param_count: 1,
        return_type: "int",
    },
    // ==========================================
    // TIME FUNCTIONS
    // ==========================================
    StdlibFunction {
        name: "time",
        category: StdlibCategory::Time,
        description: "Current Unix timestamp in milliseconds",
        param_count: 0,
        return_type: "int",
    },
    StdlibFunction {
        name: "sleep",
        category: StdlibCategory::Time,
        description: "Sleep for specified milliseconds",
        param_count: 1,
        return_type: "void",
    },
    // ==========================================
    // CRYPTO FUNCTIONS (Web3-ready)
    // ==========================================
    StdlibFunction {
        name: "hash",
        category: StdlibCategory::Crypto,
        description: "Generic hash function (defaults to keccak256)",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "keccak",
        category: StdlibCategory::Crypto,
        description: "Keccak-256 hash (Ethereum standard)",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "sha256",
        category: StdlibCategory::Crypto,
        description: "SHA-256 hash",
        param_count: 1,
        return_type: "string",
    },
    // ==========================================
    // AI FUNCTIONS (STEP 52)
    // ==========================================
    StdlibFunction {
        name: "ai.generate",
        category: StdlibCategory::AI,
        description: "Generate text using AI (prompt in, text out)",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "ai.embed",
        category: StdlibCategory::AI,
        description: "Generate embeddings for text",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "ai.classify",
        category: StdlibCategory::AI,
        description: "Classify text into categories",
        param_count: 1,
        return_type: "string",
    },
    // ==========================================
    // FILE SYSTEM FUNCTIONS (with security)
    // ==========================================
    StdlibFunction {
        name: "fs.read",
        category: StdlibCategory::FileSystem,
        description: "Read file contents (requires FS_READ capability)",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "fs.write",
        category: StdlibCategory::FileSystem,
        description: "Write file contents (requires FS_WRITE capability)",
        param_count: 2,
        return_type: "int",
    },
    StdlibFunction {
        name: "fs.delete",
        category: StdlibCategory::FileSystem,
        description: "Delete file (requires FS_DELETE capability)",
        param_count: 1,
        return_type: "int",
    },
    // ==========================================
    // WEB3 FUNCTIONS (STEP 53)
    // ==========================================
    //
    // These were callable - lowering, codegen and the runtime all handled them -
    // but were missing from this registry. Anything that consults the registry
    // therefore treated them as unlisted, so a `web3.wallet()` result was typed
    // as an integer and `println` printed the address instead of the address
    // string.
    StdlibFunction {
        name: "web3.wallet",
        category: StdlibCategory::Web3,
        description: "Get the active wallet address",
        param_count: 0,
        return_type: "string",
    },
    StdlibFunction {
        name: "web3.sign",
        category: StdlibCategory::Web3,
        description: "Sign a message with the active wallet",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "web3.verify",
        category: StdlibCategory::Web3,
        description: "Verify a signature (1 for valid, 0 for invalid)",
        // Two arguments - a message and a signature, each one pointer since RFC
        // 0009. The import is declared with four machine parameters, which is
        // where the 4 came from; counting those would demand four arguments at
        // the call site and reject every correct call.
        param_count: 2,
        return_type: "int",
    },
    StdlibFunction {
        name: "web3.keccak",
        category: StdlibCategory::Web3,
        description: "Keccak-256 hash (Ethereum standard)",
        param_count: 1,
        return_type: "string",
    },
    StdlibFunction {
        name: "web3.balance",
        category: StdlibCategory::Web3,
        description: "Get a wallet balance",
        param_count: 1,
        return_type: "int",
    },
    StdlibFunction {
        name: "web3.send",
        category: StdlibCategory::Web3,
        description: "Send a transaction",
        param_count: 1,
        return_type: "string",
    },
];

/// Generate human-readable documentation for stdlib
pub fn generate_docs() -> String {
    let mut docs = String::new();

    docs.push_str("# ASTRIXA Standard Library Reference\n\n");
    docs.push_str("Built-in functions available in all ASTRIXA programs.\n\n");

    for category in &[
        StdlibCategory::Core,
        StdlibCategory::Math,
        StdlibCategory::Time,
        StdlibCategory::Crypto,
        StdlibCategory::AI,
        StdlibCategory::FileSystem,
        StdlibCategory::Web3,
    ] {
        docs.push_str(&format!("## {:?} Functions\n\n", category));

        let funcs = get_by_category(category.clone());
        for func in funcs {
            docs.push_str(&format!("### `{}()`\n", func.name));
            docs.push_str(&format!("{}\n\n", func.description));
            docs.push_str(&format!("**Params:** {}\n", func.param_count));
            docs.push_str(&format!("**Returns:** `{}`\n\n", func.return_type));
        }
    }

    docs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_stdlib() {
        assert!(is_stdlib("print"));
        assert!(is_stdlib("time"));
        assert!(is_stdlib("hash"));
        assert!(!is_stdlib("custom_func"));
    }

    #[test]
    fn test_get_stdlib_info() {
        let info = get_stdlib_info("print").unwrap();
        assert_eq!(info.name, "print");
        assert_eq!(info.category, StdlibCategory::Core);
    }

    #[test]
    fn test_get_by_category() {
        let core_funcs = get_by_category(StdlibCategory::Core);
        assert!(core_funcs.len() >= 3);

        let math_funcs = get_by_category(StdlibCategory::Math);
        assert!(math_funcs.len() >= 3);
    }

    #[test]
    fn test_all_categories_covered() {
        // Ensure we have functions in all categories
        assert!(!get_by_category(StdlibCategory::Core).is_empty());
        assert!(!get_by_category(StdlibCategory::Math).is_empty());
        assert!(!get_by_category(StdlibCategory::Time).is_empty());
        assert!(!get_by_category(StdlibCategory::Crypto).is_empty());
    }

    #[test]
    fn every_specialised_builtin_is_in_the_registry() {
        // Lowering, codegen and the runtime all know about the AI, Web3 and
        // filesystem builtins, but the registry was missing the Web3 ones. The
        // type checker consults the registry to decide whether a call returns a
        // host string, so an unlisted builtin is typed as an integer and
        // printing it emits an address instead of the text.
        //
        // Checking each family against the registry keeps the two in step: a
        // builtin that becomes callable has to be described, and this fails
        // until it is.
        for name in [
            "ai.generate",
            "ai.embed",
            "ai.classify",
            "web3.wallet",
            "web3.sign",
            "web3.verify",
            "web3.keccak",
            "web3.balance",
            "web3.send",
            "fs.read",
            "fs.write",
            "fs.delete",
        ] {
            assert!(
                is_stdlib(name),
                "'{name}' is handled by lowering and codegen but missing from STDLIB_FUNCTIONS"
            );
        }
    }

    #[test]
    fn string_returning_builtins_are_the_ones_that_hand_back_a_pointer() {
        // Sanity check on the field the type checker keys off: these builtins
        // write into host memory and return its address, so they must be typed
        // as returning a host string. `fs.write` returns a status code and
        // `web3.balance` a number, so they must not be.
        for name in [
            "ai.generate",
            "ai.embed",
            "ai.classify",
            "fs.read",
            "hash",
            "keccak",
            "sha256",
            "input",
            "web3.wallet",
            "web3.sign",
            "web3.keccak",
            "web3.send",
        ] {
            assert!(
                returns_host_string(name),
                "'{name}' returns a host string and should be typed as one"
            );
        }

        for name in [
            "print",
            "println",
            "len",
            "abs",
            "fs.write",
            "web3.balance",
            "web3.verify",
        ] {
            assert!(
                !returns_host_string(name),
                "'{name}' does not return a host string"
            );
        }
    }

    #[test]
    fn a_user_function_is_not_a_builtin_that_returns_text() {
        // The registry is the only source here, so an unlisted name - which is
        // what every user-defined function looks like - must not match.
        //
        // The name changed when `Type::HostString` went away in RFC 0009. What is
        // asserted did not: a user function returning text is a *user* function
        // and is typed from its signature, not from this registry, and the two
        // views have to stay distinguishable or lowering would ask the registry
        // about a name it has never heard of.
        assert!(!returns_host_string("analyze_reason"));
        assert!(!returns_host_string("should_approve"));
        assert!(!returns_host_string(""));
    }

    #[test]
    fn every_string_builtin_is_typed_as_a_string() {
        // `builtin_return_type` is the view of the registry that the type checker
        // uses, and it maps every `return_type: "string"` entry to `Type::String`.
        // `returns_host_string` has to agree with it for every entry, or one of the
        // two would be reasoning from a different idea of which builtins return
        // text.
        for f in STDLIB_FUNCTIONS {
            let declared = f.return_type == "string";
            assert_eq!(
                returns_host_string(f.name),
                declared,
                "returns_host_string disagrees with return_type for '{}'",
                f.name
            );
            assert_eq!(
                builtin_return_type(f.name) == crate::types::Type::String,
                declared,
                "builtin_return_type disagrees with return_type for '{}'",
                f.name
            );
        }
    }

    #[test]
    fn int_builtins_are_typed_as_int_and_user_functions_as_unknown() {
        // The type checker has to tell `print(abs(x))` - one number - apart from
        // `print(s)` - one pointer - or it picks the wrong import. An unknown name
        // is a user function and is resolved from its signature instead, so it must
        // not be guessed at here.
        assert_eq!(builtin_return_type("abs"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("len"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("web3.balance"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("web3.verify"), crate::types::Type::Int);
        assert_eq!(
            builtin_return_type("ai.generate"),
            crate::types::Type::String
        );
        assert_eq!(builtin_return_type("fs.read"), crate::types::Type::String);
        assert_eq!(
            builtin_return_type("analyze_reason"),
            crate::types::Type::Unknown
        );
        assert_eq!(builtin_return_type("nope"), crate::types::Type::Unknown);
    }
}
