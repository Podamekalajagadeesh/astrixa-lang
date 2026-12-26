# Core Language v0 (Observed Baseline)

This document describes the **currently observed** ASTRIXA language behavior (M1 baseline). It is based on compiler code/docs (`compiler/src/*`, `docs/STATUS_REFERENCE.md`, RFCs) and is not a promise of future semantics.

## 1. Scope
- Covers the language accepted by the current Rust compiler pipeline (`compiler/src/pipeline.rs`) and lowered to WAT/WASM.
- Includes the experimental contract-MVP syntax present in compiler/parser paths (RFC 0013) as **experimental/profile-specific**, not core app-language stability.

## 2. Compilation model (observed)
- Pipeline: lex/parse -> module load/import inline -> typecheck -> lower (with type info) -> optimize -> WASM codegen (`pipeline.rs`).
- Output: WebAssembly text (WAT). Tooling (`wat2wasm`) assembles to binary.
- Browser playground compiles source to wasm binary via compiler web API (`compiler/src/web.rs`).

## 3. Lexical/syntax elements (observed)
- Comments: `//` line comments and `/* ... */` block comments.
- Identifiers, numeric literals, string literals, bool literals (`true`/`false`).
- Declarations: `fn`, `let` (top-level and local), `struct`, `import`, `export`.
- Experimental (compiler MVP): `contract`, `state`, `event` (see profile section; not a production chain language).

## 4. Types (observed)
### Implemented/core (app baseline)
- `int` (signed 32-bit, WASM i32-backed), `float`, `bool`, `string`, `array` (homogeneous; int/string elements), `void` (return absence/internal).
- User-defined records (`struct`) with typed fields.

#### Int arithmetic semantics (current)
- `int` values are signed 32-bit integers (`i32` range: `-2147483648` to `2147483647`).
- Integer literals outside that range are compile-time errors (`AX-TYP-0001`), except the source form `-2147483648` which is accepted.
- Addition, subtraction, multiplication, and unary negation use two's-complement wrapping i32 semantics (they wrap modulo 2^32 in i32 bit space).
- Division and remainder follow WebAssembly signed i32 behavior: division by zero traps; `-2147483648 / -1` traps; remainder by zero traps; `-2147483648 % -1` yields `0`.
- Signed comparisons use i32 semantics.
- Constant folding preserves these semantics (no fold for trap cases; folded overflow results wrap as i32).
- Checked/saturating arithmetic APIs are not implemented yet.

### Experimental contract-MVP types (profile-specific)
- `address`, `u64`, `u256`, `bytes`, `bytes32`, `map` exist in contract-MVP/typechecker/codegen paths (RFC 0013 / STATUS_REFERENCE).
- These are not evidence of a production blockchain VM or full 256-bit runtime semantics.

### Not implemented (core)
- Generics, traits/interfaces, enums/algebraic data types, `Option`/`Result` as language std types, tuples, first-class functions/closures, async/await.

## 5. Functions and calls
- Function declaration: `fn name(params...) { ... }` or no-param form `fn name { ... }` (observed usage).
- Parameters may be unannotated (inferred by use/calls) or annotated.
- Return annotations supported (`-> type`) and checked against body (RFC 0008 / STATUS).
- `return` with or without value supported; missing-value return on non-void declared return is an error.
- Builtin calls are resolved against compiler stdlib registry (`compiler/src/stdlib.rs`) plus special handling (e.g. uncallable `web3.verify`).
- User/module function calls resolve via module loader/import rules.

## 6. Modules/imports/exports (observed)
- `import "math"` and `import math` supported.
- Module exports are callable as qualified names (`math.add`) and in some contexts unqualified if unambiguous.
- Local declarations shadow imported names.
- Ambiguous imported names require qualification.
- Exported functions from `.ax` modules are inlined/resolved by loader.
- Stdlib parse reality (current): `stdlib/math.ax` and `stdlib/risk.ax` parse; several other stdlib `.ax` files are design sketches not parseable by current language.

## 7. Statements and control flow (observed)
- `let` bindings and assignment.
- `if` / `else` / `else if` chains.
- `while` loops.
- `for i in a..b { }` (half-open range, observed by docs/tests/status).
- `break` and `continue` in loops (innermost loop semantics).
- `match` with literal/binding/`_` patterns; exhaustiveness checks per current compiler rules.
- `try/catch` parses but is **rejected** by compiler (RFC 0011 decision; control transfer not implemented).

## 8. Expressions/operators (observed)
- Arithmetic: `+ - * / %`
- Comparison: `== != < <= > >=`
- Logical: `&& || !` (short-circuit behavior documented)
- Unary minus
- Function calls, member access, array indexing, record literals
- No string concatenation (`+` on text not supported)

## 9. Arrays and records (observed)
- Arrays: literals, indexing, assignment, passed to functions; homogeneous (int or string, not mixed). Runtime bounds checks.
- Records: struct literals require all fields; field read/write; nested records by value; passed/returned as values (pointer-like representation in wasm model).
- No methods, no generics, no field-level string map/state model for contracts in core app language.

## 10. Errors and diagnostics
- Compiler produces parse/type diagnostics (grouped in some paths) via `CompileError`/pipeline.
- `panic(text)` is a builtin that traps/terminates via host.
- `web3.verify` is a compile-time rejected uncallable builtin (specific error message in stdlib registry).

## 11. Determinism-relevant language/runtime observations
- Core evaluation is generally deterministic for pure code, but some builtins are nondeterministic or mode-dependent (`rand`, `time`, live AI/Web3/network/filesystem/process effects).
- M1 does not change this behavior; it documents and classifies it.

## 12. Known unsupported/misaligned areas (M1 baseline)
- `try/catch` syntax exists historically but is rejected.
- Many docs/examples outside the supported set are design sketches (especially old `docs/intro.md` sections; some stdlib `.ax` files).
- Contract syntax exists as experimental MVP (RFC 0013) but is not a general stable contract language and not a chain VM.
- No ownership/borrow system; linear-memory allocator has no free (leak/growth behavior).

## 13. Evidence map
- Parser/AST/types/lowering/codegen: `compiler/src/parser.rs`, `ast.rs`, `typechecker.rs`, `lowering.rs`, `codegen/wasm.rs`
- Module loading/import behavior: `compiler/src/loader.rs`
- Builtin resolution/uncallable/arg kinds: `compiler/src/stdlib.rs`
- Pipeline: `compiler/src/pipeline.rs`
- Behavior/status claims: `docs/STATUS_REFERENCE.md`, `rfcs/0008`, `rfcs/0009`, `rfcs/0010`, `rfcs/0011`, `rfcs/0013`
