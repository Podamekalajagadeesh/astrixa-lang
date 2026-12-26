# String/Memory ABI Draft (NON-NORMATIVE)

**Status:** Draft, non-normative (M1).  
This document records verified current behavior and unresolved questions. It must not be treated as a complete or guaranteed ABI contract.

## 1. Why non-normative
Current string/memory behavior is sufficient for existing runtimes/tests but underspecified for a stable ABI. M1 documents observations only and defers normative guarantees until ownership, validity, lifetime, and growth rules are defined.

## 2. Verified current behavior (observed)

### 2.1 Linear memory and allocator
- Compiled modules export linear memory (`memory`).
- Hosts obtain memory from `instance.exports.memory` after instantiation (`runtime/run.js`, `runtime/run_secure.js`, `run_contract.js`).
- Compiler emits a bump allocator and exports `__alloc` (`compiler/src/codegen/wasm.rs` comments/emission).
- `__alloc` grows memory as needed and traps (`unreachable`) on out-of-bounds/overflow conditions; it does not return an invalid pointer.
- No free/deallocation mechanism is implemented (bump allocator only).

### 2.2 String representation (current v0)
- Source string values are represented as `i32` pointers to bytes in linear memory.
- String literals are stored NUL-terminated in emitted module data (RFC 0009/codegen behavior).
- Host-returned strings are written as UTF-8 bytes plus trailing `0` and returned as pointer (`allocHostString` in Node runtimes).
- Runtimes read strings by scanning to NUL (`decodeCString` / `cStringBytes`).
- `string_eq` compares byte sequences up to NUL-terminated representation (runtime implementation).

### 2.3 Host allocation behavior
- Open/secure runtimes prefer module-exported `__alloc` for host-returned strings to avoid dual-cursor heap corruption.
- A fallback end-of-memory cursor exists for pre-export modules (legacy fallback; not safe as a general allocator model).
- Secure runtime validates bounds for some operations and throws `SecurityError` on invalid ranges; open runtime checks are lighter.

### 2.4 Integer/ABI interaction
- ABI uses `i32` pointers/lengthless string pointers and i32 integer values.
- `web3.balance` truncates 256-bit wei values to i32 in runtime/provider logic (documented warning behavior).

## 3. Known gaps / unresolved questions (must be resolved before normative)

### 3.1 Encoding and bytes
- Is `string` required to be valid UTF-8, or are arbitrary byte sequences permitted?
- How are embedded NUL bytes handled for `string` vs future `bytes`?
- Which builtins operate on text vs raw bytes (beyond current `len`/hash behavior)?

### 3.2 Pointer validity and safety
- What are valid pointer ranges and null-pointer semantics?
- Is pointer provenance restricted to module memory regions (data/heap)?
- Required alignment (if any) for `__alloc` and host writers?
- Uniform bounds-check/error behavior across all runtimes?

### 3.3 Ownership and lifetime
- Who owns host-allocated returned strings? (currently effectively leaked/arena-by-bump)
- Lifetime guarantees across calls, memory growth, and module/runtime boundaries?
- Mutability rules for returned buffers?
- Can/should hosts reuse buffers?

### 3.4 Allocation and growth semantics
- Behavior for `__alloc(0)`, negative sizes, very large sizes, overflow.
- Maximum memory policy / growth limits.
- Deterministic failure mode when out of memory.

### 3.5 ABI shape for v1
- Keep NUL-terminated pointers for `string`?
- Adopt pointer-plus-length for `bytes` and/or `string`?
- Mixed model (`string` NUL-terminated + `bytes` ptr+len) vs uniform ptr+len?

## 4. M1 rules
- M1 documents current behavior only.
- M1 does not claim this ABI is stable, safe, or complete.
- M1 does not change compiler/runtime memory behavior.
- Any normative string/memory ABI requires a follow-up approved RFC after resolving the questions above.
