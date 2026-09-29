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
    /// A string reaches the host as a `(ptr, len)` pair, so a builtin taking one
    /// string is imported as `(param i32 i32)`. `web3.sign` is declared with two
    /// machine parameters and is called with one argument. Counting the former
    /// makes the arity check reject every correct call, so this is the source-level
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

/// A builtin that is registered and callable-looking but cannot be called, and
/// why.
///
/// `web3.verify` is the case. It takes a message and a signature, and both would
/// be source-level strings — but the import is declared with four machine
/// parameters, two `(ptr, len)` pairs. A string *literal* does push a pair, and a
/// string the host returned pushes a single NUL-terminated pointer. So
/// `web3.verify("hello", sig)` pushes three values against a four-parameter
/// import and `web3.verify(sig, sig)` pushes two, and neither module assembles:
/// `type mismatch in call, expected [i32, i32, i32, i32] but got [i32, i32, i32]`.
///
/// There is no import signature that covers both, because the language has one
/// calling convention and two string representations. Declaring the import as
/// `(param i32 i32 i32)` would accept a literal and a host string and reject two
/// of either, so the choice would be which misuse to allow.
///
/// It was always this way. What changed is that the registry records a
/// `param_count` of 2 and something now reads it, so a call passes the arity
/// check and then fails at the assembler — a valid-looking program producing an
/// unloadable module, which is the shape of failure this compiler has been
/// removing one at a time. Refusing it at the type checker names the cause.
pub fn uncallable_builtin(name: &str) -> Option<&'static str> {
    match name {
        "web3.verify" => Some(
            "a message and a signature are both strings, but they do not have the same \
             representation: a literal is a (ptr, len) pair and one the host returned is a \
             single pointer, so no single import signature accepts both. Until a calling \
             convention can pass either, 'web3.verify' cannot be called",
        ),
        _ => None,
    }
}

/// Check if a function name is a standard library function
pub fn is_stdlib(name: &str) -> bool {
    STDLIB_FUNCTIONS.iter().any(|f| f.name == name)
}

/// Builtins that take a string argument.
///
/// Codegen represents a string as a `(ptr, len)` pair of `i32`, so these
/// imports are declared `(param i32 i32)`. Passing an integer instead leaves the
/// operand stack one value short and produces a module that fails
/// WebAssembly validation. `STDLIB_FUNCTIONS` records arity but not parameter
/// types, so the string-taking builtins are listed here for the type checker to
/// reject the mismatch with a readable diagnostic.
pub fn is_string_param_builtin(name: &str) -> bool {
    matches!(name, "print" | "println" | "panic")
}

/// Check if a function is a filesystem function
pub fn is_fs_function(name: &str) -> bool {
    matches!(name, "fs.read" | "fs.write" | "fs.delete")
}

/// Whether a builtin hands back a string that already lives in host memory.
///
/// These return a single pointer to a NUL-terminated buffer, which is a
/// different representation from a string literal: a literal is compiled to a
/// `(ptr, len)` pair. The distinction decides which host import `print` lowers
/// to, and getting it wrong prints a memory address instead of the text.
///
/// The answer is read from the registry's own `return_type` field rather than
/// a second hand-maintained list, so the two cannot drift apart. A function that
/// is not in the registry is a user function, and user functions never return a
/// host string.
pub fn returns_host_string(name: &str) -> bool {
    get_stdlib_info(name)
        .map(|f| f.return_type == "string")
        .unwrap_or(false)
}

/// The static type a stdlib builtin returns, read from the same registry field
/// `returns_host_string` uses.
///
/// Lowering needs this to choose a host import: `print` reaches the runtime as
/// `print_int` with one value or as `print_str` with a `(ptr, len)` pair, so
/// `print(abs(x))` is only correct if `abs` is known to return an int. Returning
/// `Unknown` here used to make lowering fall back to the two-value import and
/// emit a module that failed validation with a bare "type mismatch in call",
/// which is a much worse way to learn that `print` was handed a number.
///
/// A name that is not in the registry is a user function, and those are resolved
/// from the function signatures instead; `Unknown` here means "not a builtin".
pub fn builtin_return_type(name: &str) -> crate::types::Type {
    match get_stdlib_info(name).map(|f| f.return_type) {
        Some("int") => crate::types::Type::Int,
        // Every builtin declared as returning a string returns host memory, so
        // this is `HostString` rather than a `(ptr, len)` literal pair.
        Some("string") => crate::types::Type::HostString,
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
        // Two arguments - a message and a signature - each a string, and each a
        // (ptr, len) pair. The import is declared with four machine parameters,
        // which is where the 4 came from; counting those would demand four
        // arguments at the call site and reject every correct call.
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
    fn user_functions_are_never_host_strings() {
        // The registry is the only source here, so an unlisted name - which is
        // what every user-defined function looks like - must not match.
        assert!(!returns_host_string("analyze_reason"));
        assert!(!returns_host_string("should_approve"));
        assert!(!returns_host_string(""));
    }

    #[test]
    fn every_string_builtin_is_typed_as_a_host_string() {
        // `builtin_return_type` is the view of the registry that lowering uses
        // to choose a host import, and it maps every `return_type: "string"`
        // entry to `HostString`. `returns_host_string` has to agree with it for
        // every entry, or one of the two would be reasoning from a different
        // idea of which builtins hand back a pointer.
        for f in STDLIB_FUNCTIONS {
            let declared = f.return_type == "string";
            assert_eq!(
                returns_host_string(f.name),
                declared,
                "returns_host_string disagrees with return_type for '{}'",
                f.name
            );
            assert_eq!(
                builtin_return_type(f.name) == crate::types::Type::HostString,
                declared,
                "builtin_return_type disagrees with return_type for '{}'",
                f.name
            );
        }
    }

    #[test]
    fn int_builtins_are_typed_as_int_and_user_functions_as_unknown() {
        // Lowering needs to tell `print(abs(x))` - one value, so the int import -
        // apart from `print(s)` - a (ptr, len) pair, so the string import. An
        // unknown name is a user function and is resolved from the signatures
        // instead, so it must not be guessed at here.
        assert_eq!(builtin_return_type("abs"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("len"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("web3.balance"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("web3.verify"), crate::types::Type::Int);
        assert_eq!(
            builtin_return_type("ai.generate"),
            crate::types::Type::HostString
        );
        assert_eq!(
            builtin_return_type("fs.read"),
            crate::types::Type::HostString
        );
        assert_eq!(
            builtin_return_type("analyze_reason"),
            crate::types::Type::Unknown
        );
        assert_eq!(builtin_return_type("nope"), crate::types::Type::Unknown);
    }
}
