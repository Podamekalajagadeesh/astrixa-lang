# Host ABI v1 Design (FROZEN DESIGN BASELINE — PARTIALLY IMPLEMENTED — NOT A RELEASE GUARANTEE)

**Status:** ABI v1 architecture is frozen. The compiler emits the approved marker for ABI v1 binary output, and open/secure runtimes validate marker identity before rejecting ABI v1 execution as unsupported. ABI v1 execution and v1 host imports are not implemented. This is not a release guarantee.  
**Scope:** ASTRIXA language/toolchain ABI design for genuine `Int`, `U64`, `U256`, `Address`, `Bytes32`, and `Bytes` representations while preserving the existing Rust compiler + WASM architecture.

## 1. Purpose and boundaries

This document is the frozen ABI v1 architecture baseline. It exists to define a truthful target architecture after the M2 Step 4.1 audit found that `U64`, `U256`, `Address`, `Bytes32`, and `Bytes` are currently nominal/handle-level in ABI v0.

Boundaries (explicit):
- ABI v0 remains the observed historical baseline and is unchanged by this document.
- This document defines the frozen ABI v1 design; current implementation status and known limits are recorded in §§19–20.
- This repository is the language/toolchain/spec surface, not a blockchain node, ledger, consensus engine, validator network, P2P network, or native coin.
- Contract runtime remains experimental/MVP; this document does not promote it to production VM status.
- ABI v0 storage normalization differences (e.g. secure runtime raw key/mapId vs open/contract normalized i32-domain forms) remain historical observed behavior and must be handled explicitly during v1 migration; they are not normalized by this design.

## 2. Design principles (normative for this design)

1. **Preserve ABI v0 as historical baseline.** ABI v0 observations in `host-abi-v0.md` / `abi-conformance.v0.json` remain valid as legacy-observed records.
2. **Define ABI v1 independently.** v1 uses explicit versioning and typed ABI metadata; v0 signatures are not silently reinterpreted.
3. **Never silently truncate wide integers.** Any narrowing conversion must be explicit and checked/failing by policy (§11, §15.2).
4. **Never reinterpret i32 handles as canonical byte values.** Legacy i32 handles/pointers remain v0-era values; v1 canonical objects require explicit migration/conversion.
5. **Distinguish three layers:** compiler/source values, WASM/runtime memory layouts, and external serialization (host/JSON/RPC/CLI/interop). They may align but are not the same thing.
6. **Capability enforcement is separate from determinism.** Capability gates control permission; determinism profiles control reproducibility/host effects. Neither changes numeric/byte-value semantics.
7. **Consistent numeric/byte semantics across profiles.** Open, secure, and experimental contract execution profiles may differ in available imports/capabilities, but identical supported operations on identical values MUST produce identical value results (or identical specified stable error category as defined in §15).
8. **Avoid unnecessary backend rewrites.** Keep Rust compiler + WASM pipeline and existing i32+linear-memory model; extend with i64 and canonical memory objects where required.

## 3. ABI v1 value kinds (locked)

| Value kind | WASM carrier | Meaning | Used by |
|---|---|---|---|
| `i32` | `i32` | 32-bit immediate scalar value | `Int`, `Bool` (`0`/`1`), pointers/handles as ABI carriers |
| `i64` | `i64` | 64-bit immediate scalar value | `U64` |
| `ptr` | `i32` (linear-memory index) | Pointer to a canonical memory object; pointee type is defined by ABI metadata | `U256`, `Address`, `Bytes32`, fixed objects, Bytes length-prefixed object |
| `ptr_len` | `i32` + `i32` (two arguments/fields, not multi-value return) | Pointer to bytes + byte length; no NUL terminator required | `Bytes` argument passing (MVP ABI) |
| `fixed_obj` (metadata kind) | represented as `ptr` at WASM boundary | Pointer to object with ABI-declared fixed byte size | `Address` (20), `Bytes32` (32), `U256` (32-byte canonical encoding) |
| `bytes_obj` (metadata kind) | args as `ptr_len`; returned/stored as `ptr` to length-prefixed object | Length-aware byte object | `Bytes` |

Notes (locked for design):
- “Pointer” means a validated offset in exported linear memory, not a host JS object reference.
- A `ptr` value kind alone is insufficient without pointee type/size metadata; ABI v1 metadata MUST include pointee kind/size.
- No new WASM reference types are required; v1 stays within WASM MVP-compatible value/memory model.
- `Bool` ABI carrier is `i32` (`0` = false, `1` = true).
- `String` ABI v0 coexistence: current `String` remains an i32 pointer to NUL-terminated UTF-8 bytes (ABI v0 observed). String v1 migration is deferred (see §10A).

### Mapping to language types (locked)

| Language type | ABI value kind | WASM representation | Notes |
|---|---|---|---|
| `Int` | `i32` | `i32` value | Signed 32-bit semantics preserved. |
| `Bool` | `i32` | `i32` value (`0`/`1`) | Preserves existing i32 boolean practice. |
| `U64` | `i64` | `i64` value | Real unsigned 64-bit value; no i32 handle. |
| `U256` | `fixed_obj(32)` carried as `ptr` | `i32` pointer to canonical 32-byte big-endian object | Internal arithmetic may use 4x64-bit limbs (not ABI-visible). |
| `Address` | `fixed_obj(20)` carried as `ptr` | `i32` pointer to canonical 20-byte object | Byte-content identity; not numeric i32. |
| `Bytes32` | `fixed_obj(32)` carried as `ptr` | `i32` pointer to canonical 32-byte object | Distinct from `U256`. |
| `Bytes` | `bytes_obj` | args: `ptr_len` (`i32 ptr`, `i32 len`); returns/stored: `i32` ptr to `{len:i32,data[len]}` | Length-aware; embedded NUL allowed. |
| `String` (v0 legacy) | `ptr` (NUL-terminated C-string) | `i32` pointer | Existing ABI v0 behavior preserved; v1 migration deferred. |

## 4. Canonical representation table (locked)

All rows are design-locked for ABI v1. Runtime execution remains unsupported; see §§19–20 for the implemented subset and limits.

| Type | Canonical representation (compiler-level) | WASM representation | Memory layout | Alignment | Ownership | External encoding |
|---|---|---|---|---|---|---|
| `Int` | Signed 32-bit integer | `i32` | No heap object required; immediate value / stack-local / i32 slot | i32 value rules | Value copy | JSON number (i32 range) or decimal string; never widened silently |
| `U64` | Unsigned 64-bit integer | `i64` | No heap object required; immediate value / stack-local / i64 slot | i64 value rules | Value copy | Canonical decimal string for JSON/CLI interchange; `0x` hex allowed only where explicitly declared by an API; JS BigInt at JS host boundary; never JS Number for full range |
| `U256` | Unsigned 256-bit integer | `i32` pointer to canonical 32-byte big-endian object | 32 bytes, fixed length, big-endian byte order (byte 0 = most significant, byte 31 = least significant) | 4-byte minimum allocation alignment | Callee-allocated by default for returns; borrowed/read-only input by default; no GC | Canonical fixed-width 32-byte big-endian bytes. Textual form: `0x` + 64 lowercase hexadecimal digits. Ethereum RPC quantity encoding is separate explicit adapter format (not canonical ABI/storage/object encoding) |
| `Address` | 20-byte address value | `i32` pointer to canonical 20-byte object | 20 bytes, fixed length, raw bytes | 1-byte content; 4-byte allocation alignment minimum | Same as fixed objects | 0x-prefixed hex (40 hex chars); lowercase canonical output; checksum formatting optional at presentation layer |
| `Bytes32` | 32-byte fixed byte value | `i32` pointer to canonical 32-byte object | 32 bytes, fixed length, raw bytes | 1-byte content; 4-byte allocation alignment minimum | Same as fixed objects | 0x-prefixed hex (64 hex chars) or byte buffer |
| `Bytes` | Length-aware byte sequence | args: `ptr_len`; return/stored: `ptr` to length-prefixed object | Length-prefixed object `{len: i32, data: [u8; len]}`; no NUL terminator required | 4-byte alignment for header/length; data byte-addressed | Borrowed read-only inputs by default; explicit copy; callee-allocated return/stored object by default; no GC | Byte buffer, hex, or base64 (API-declared); not NUL-terminated C string |

## 5. Int (locked)

- Full signed 32-bit range: `-2^31` (`-2147483648`) to `2^31-1` (`2147483647`).
- WASM representation: `i32`.
- Arithmetic: add/sub/mul wrap in two's-complement 32-bit (current behavior preserved).
- Division/remainder: trap on division by zero; division traps on `INT_MIN / -1`; `INT_MIN % -1 == 0`.
- Comparisons: signed i32.
- Literal parsing: decimal/hex forms as currently supported by lexer/parser; out-of-i32-range Int literals rejected; `-2147483648` accepted via existing negation/literal rule.
- JS/host interoperability: may cross as JS number for Int paths; host must normalize to i32 where required. Do not use Int carrier for U64/U256/Address/Bytes32/Bytes.

## 6. U64 (locked)

- Full unsigned 64-bit range: `0` to `2^64-1`.
- WASM representation: `i64`.
- Arithmetic: add/sub/mul wrap modulo `2^64` (deterministic fixed-width unsigned arithmetic).
- Division/modulo by zero: trap (deterministic).
- Division/modulo/remainder: unsigned.
- Comparisons: unsigned 64-bit.
- Literal parsing: accept decimal and `0x`-hex literals within unsigned 64-bit range. Reject negative literals for `U64`. Reject values > `2^64-1` at compile time when statically known. Unsupported literal forms remain unsupported unless lexer/parser support is explicitly added.
- JS BigInt interoperability (required): JS host boundary uses `BigInt` for U64 values (or canonical decimal/hex string in JSON/CLI surfaces where BigInt is unavailable/unsuitable). JS `Number` MUST NOT be used for full-range U64 values. Runtimes/SDKs must validate range (`0 <= x <= 2^64-1`) and integer-ness.
- External serialization default: canonical decimal string for JSON/CLI interchange; `0x` hex allowed only where explicitly declared by an API.
- Checked arithmetic APIs are deferred (not part of this frozen baseline).

## 7. U256 (locked)

### 7.1 Representation layers (separate concepts)

| Layer | Definition | Locked? |
|---|---|---|
| A. Internal arithmetic representation | How compiler/runtime computes U256. MAY use four 64-bit limbs as an internal implementation convention. | Limb count/usage locked as internal convention; not ABI-visible |
| B. In-memory canonical object byte order | Byte order of the 32-byte ABI-visible object in linear memory. | **Locked:** 32-byte big-endian (byte 0 MSB, byte 31 LSB) |
| C. External ABI serialization | Canonical ASTRIXA ABI v1 encoding for host/runtime/JSON/CLI/storage. | **Locked:** fixed-width 32-byte big-endian; textual `0x` + 64 lowercase hex digits |
| D. Ethereum RPC quantity encoding | Ethereum JSON-RPC-style quantity string (`0x` prefixed, minimal hex, no unnecessary leading zeros except zero) | **Locked as separate adapter format only** (not canonical ABI/storage/object encoding) |
| E. Fixed-width Ethereum-compatible 32-byte encoding | Exactly 32 bytes, big-endian, zero-padded | **Locked:** same byte form as C for binary interop |

**Rule:** Internal limb representation (A) is independent from in-memory canonical object byte order (B), which is independent from external adapter encodings (D). C and E share the same canonical fixed-width big-endian byte representation. D MUST NOT be confused with C/E.

### 7.2 Internal arithmetic convention (locked, non-ABI-visible)

- Internal arithmetic MAY use four unsigned 64-bit limbs.
- Limb index 0 is the least-significant 64-bit limb. Limb index 1 is more significant, limb index 2 more significant, limb index 3 is the most-significant 64-bit limb.
- This limb ordering is an internal implementation convention only. It is not an external ABI guarantee and must not be exposed in ABI metadata, serialized object layout, or host-visible contracts.
- Byte-to-limb conversion (for the locked 32-byte big-endian object B):
  - Let bytes `b[0]..b[31]` be the canonical in-memory object where `b[0]` is most significant and `b[31]` is least significant.
  - `limb0 = u64_be(b[24]..b[31])` (least significant)
  - `limb1 = u64_be(b[16]..b[23])`
  - `limb2 = u64_be(b[8]..b[15])`
  - `limb3 = u64_be(b[0]..b[7])` (most significant)
  - where `u64_be(x0..x7)` assembles a 64-bit unsigned integer with `x0` as the most significant byte of that limb.
- Limb-to-byte conversion is the inverse: write limb3 to bytes 0..7, limb2 to 8..15, limb1 to 16..23, limb0 to 24..31, each as big-endian u64.
- Implementations MAY use a different internal strategy if they produce identical observable results for B/C/E semantics and all arithmetic/serialization behavior.

### 7.3 Arithmetic and comparison (locked)

- Full unsigned 256-bit integer semantics.
- Addition/subtraction/multiplication wrap modulo `2^256` (deterministic fixed-width arithmetic).
- Division/modulo by zero: trap (deterministic).
- Division/modulo: unsigned.
- Comparison: unsigned 256-bit compare.
- No silent truncation to i32/i64.
- Checked arithmetic APIs are deferred.

### 7.4 Literal parsing (locked)

- Decimal and `0x`-hex literals accepted across full unsigned 256-bit range.
- Reject negative literals and values > `2^256-1`.
- Compiler may parse large literals as big-integer tokens internally, but must not lower as i32/i64 scalar constants.

### 7.5 Host interoperability and external encoding (locked)

- Canonical external ABI serialization (C): fixed-width 32-byte big-endian bytes. Textual form: `0x` + 64 lowercase hexadecimal digits.
- Fixed-width Ethereum-compatible 32-byte encoding (E): identical byte form to C.
- Ethereum RPC quantity encoding (D): explicit adapter-only conversion for JSON-RPC interop (`0x0`, `0xff`, ... minimal hex). Conversion to/from U256 must be checked and explicit at RPC boundary.
- JS BigInt is acceptable for value transport/SDK APIs when range-checked; canonical bytes/hex remain required ABI-safe forms. Never JS Number for U256 values.
- Host boundary may use canonical 32-byte buffer or canonical hex string per selected API.

## 8. Address (locked)

- Canonical representation: exactly 20 bytes.
- WASM carrier: `i32` pointer to fixed 20-byte object.
- Hex parsing/serialization: `0x` + 40 hex chars. Input: case-insensitive hex accepted. Output: canonical lowercase hex. Strict ABI parsers should reject unprefixed form; lenient tooling may accept unprefixed 40-hex form only when explicitly documented.
- Invalid-length behavior: reject (compile-time for literals/constants where possible; runtime/host boundary validation otherwise).
- All-zero address (`0x000...000`, 20 zero bytes) is a valid value unless a higher-level protocol/profile forbids it; ABI core MUST NOT reject it solely for being zero.
- Equality: bytewise equality over 20 bytes (not pointer identity).
- Explicit conversions: only to/from `Bytes`/fixed-byte forms via explicit checked conversion APIs; no Int/U64/U256 implicit conversion.
- Host-boundary encoding: 20-byte buffer or canonical hex string.
- Checksum formatting (EIP-55 style): presentation/SDK/runtime formatting responsibility, not compiler core semantics.

## 9. Bytes32 (locked)

- Canonical representation: exactly 32 bytes.
- WASM carrier: `i32` pointer to fixed 32-byte object.
- Hex parsing/serialization: `0x` + 64 hex chars (case-insensitive input; canonical lowercase output).
- Equality: bytewise over 32 bytes.
- Relationship to U256: same byte width, different semantic domain. `Bytes32` is raw fixed bytes; `U256` is unsigned integer. No implicit interchange.
- Explicit conversions: `Bytes32 <-> U256` only via explicit, documented encoding conversion using the locked canonical 32-byte big-endian representation. `Bytes32 <-> Bytes` only by explicit checked fixed-length conversion.
- Host-boundary encoding: 32-byte buffer or hex string.

## 10. Bytes (locked)

- Length-aware representation required. No NUL terminator required; embedded zero bytes MUST be supported.
- Layout (locked): length-prefixed object in linear memory: `i32 len` (byte length, >= 0) followed immediately by `len` bytes of data. Total minimum object size = `4 + len` bytes.
- Arguments use `(ptr:i32, len:i32)` (ptr to data bytes, len authoritative). Returned/stored Bytes use a pointer to the length-prefixed object.
- Empty Bytes: valid value with `len == 0`; pointer must be valid and no data bytes are read.
- Negative lengths are invalid and MUST be rejected.
- Maximum representable length: `len` MUST be non-negative and `<= i32::MAX`; `4 + len` MUST be computed with overflow-safe arithmetic and MUST be within linear memory bounds. Implementations MUST reject lengths that violate these constraints.
- Bounds checking: all reads/writes/slices/copies must be bounds-checked before dereference/copy.
- Allocation/alignment: allocated by module allocator (`__alloc`) or equivalent ABI-declared allocator; 4-byte alignment minimum for object header.
- Ownership: borrowed read-only inputs by default; explicit copy operations; callee-allocated returned objects by default; no GC or automatic deallocation guarantee.
- Explicit copy must be overlap-safe (memmove-like semantics). Mutable aliasing/overlapping writes are forbidden unless a future API explicitly defines them.
- UTF-8 distinction: `Bytes` is arbitrary binary. No implicit UTF-8 validation unless API states it.
- Runtime interoperability: byte buffers or hex/base64 string encodings at host/JSON boundaries; APIs must declare encoding.

## 10A. String and Bytes coexistence (locked deferral)

### Current ABI v0 String (preserved)
- Representation: `i32` pointer to NUL-terminated bytes in linear memory.
- Encoding: UTF-8 intended in current practice; current runtimes treat bytes as NUL-terminated C-string bytes.
- Embedded zero bytes: not safely representable in v0 String (NUL terminates scan).
- Length: derived by scanning to NUL (or known at literal emission); no explicit length field.
- Existing behavior remains unchanged.

### ABI v1 String migration (deferred)
- String v1 migration is explicitly deferred.
- No silent change to existing v0 String semantics is allowed.

### ABI v1 Bytes (locked)
- Length-aware arbitrary bytes; embedded zeros allowed; no UTF-8 requirement.
- Coexists with legacy v0 String because types/carriers are distinct at ABI metadata level.

### Coexistence rules (locked)
- `String` (v0) and `Bytes` (v1) MUST NOT be implicitly interchangeable.
- `String -> Bytes`: explicit conversion. Copy bytes excluding NUL terminator; result length is byte count.
- `Bytes -> String`: explicit conversion with UTF-8 validation required. Invalid UTF-8 sequences MUST be rejected deterministically with stable `invalid-utf8` / invalid-ABI-data error category. Lossy conversion is deferred (not in core ABI/compiler semantics).
- Text encoding/decoding at host boundaries must declare UTF-8 for String and binary encoding (hex/base64/raw bytes) for Bytes.
- Existing v0 builtins that take String pointers remain v0 String ABI until explicitly versioned/migrated.

## 11. Explicit conversions (locked)

No implicit narrowing, truncation, or representation-changing conversions.

| From -> To | Status | Rule |
|---|---|---|
| `Int -> U64` | checked numeric | allowed only if `Int >= 0` |
| `U64 -> Int` | checked numeric | allowed only if value fits signed i32 |
| `Int -> U256` | checked numeric | allowed only if `Int >= 0` |
| `U256 -> Int` | checked numeric | allowed only if value fits signed i32 |
| `U64 -> U256` | lossless widening | allowed |
| `U256 -> U64` | checked narrowing | allowed only if value fits u64 |
| `Bytes32 -> U256` | explicit encoding conversion | allowed using locked canonical 32-byte big-endian representation |
| `U256 -> Bytes32` | explicit encoding conversion | allowed using locked canonical 32-byte big-endian representation |
| `Address -> Bytes` | explicit fixed-to-bytes copy/view | allowed (length 20) |
| `Bytes32 -> Bytes` | explicit fixed-to-bytes copy/view | allowed (length 32) |
| `Bytes -> Address` | checked decode/conversion | allowed only if length == 20 and validation passes |
| `Bytes -> Bytes32` | checked decode/conversion | allowed only if length == 32 |
| `String(v0) -> Bytes` | explicit copy/conversion | copy string bytes (excluding NUL terminator) |
| `Bytes -> String` | explicit checked conversion | UTF-8 validation required; invalid UTF-8 rejected deterministically |
| Hex string -> Address/Bytes32/Bytes/U256 | explicit decode | checked syntax/length/range; encoding form must be declared |
| Address/Bytes32/Bytes/U256 -> hex string | explicit encode | canonical output rules required |
| Any other pair not listed | unsupported | compile-time error / explicit API required |

Invalid checked conversion or decode failure: deterministic stable error category (`invalid-conversion` or `invalid-abi-data` as applicable). No implicit fallback.

## 12. Deferred policies (explicitly deferred)

### 12.1 Checked/saturating arithmetic APIs (deferred)
- Default arithmetic is locked (§6, §7.3). Checked/saturating/non-trapping arithmetic API variants are deferred and MUST NOT change default operator semantics.

### 12.2 WASM multi-value return optimization (deferred)
- Not assumed for ABI v1 MVP. May be considered only with toolchain evidence and versioned ABI extension.

### 12.3 Lossy UTF-8 conversion utility (deferred)
- Not in core ABI/compiler semantics. Core `Bytes -> String` remains reject-on-invalid-UTF-8.

### 12.4 Bytes capacity/growth header extension (deferred)
- `{cap,len,data}` or similar is deferred. MVP layout is `{len,data}`.

### 12.5 Recoverable Result/option conversion ABI (deferred)
- Recoverable conversions deferred. MVP invalid checked conversions fail deterministically (stable error category).

## 13. Function calls, parameters, returns, and ABI metadata (locked)

### 13.1 MVP calling convention (locked)

#### Arguments
- `Int`: one `i32` param.
- `Bool`: one `i32` param (`0`/`1`).
- `U64`: one `i64` param.
- `Address`: one `i32` param (`ptr` to 20-byte fixed object).
- `Bytes32`: one `i32` param (`ptr` to 32-byte fixed object).
- `U256`: one `i32` param (`ptr` to 32-byte canonical big-endian object).
- `Bytes`: two `i32` params `(ptr, len)` as `ptr_len` pair. No NUL terminator required; `len` is authoritative.
- `String` (v0 legacy): one `i32` param (`ptr` to NUL-terminated bytes), unchanged.

#### How `ptr_len` arguments are represented
- In WASM function signatures: two consecutive i32 parameters in declared ABI order: first pointer, second length.
- ABI metadata must mark them as one logical `Bytes` argument with carrier `ptr_len` (not two independent Int args).
- Validation before use: `len >= 0`; `ptr + len` (and `ptr+4+len` for objects where applicable) must be computed with overflow-safe arithmetic and be within linear memory bounds; zero-length is allowed.

#### How a returned byte slice is represented (no multi-value)
- Return one `i32` pointer to a length-prefixed Bytes object in linear memory: header `len:i32` followed by `len` data bytes.
- Caller reads length from header after validating pointer/bounds.
- WASM multi-value returns are not assumed and are deferred.

#### How fixed-size objects are returned
- Return one `i32` pointer to the canonical fixed-size object (`U256`=32 bytes, `Address`=20 bytes, `Bytes32`=32 bytes).

#### Who allocates returned objects
- Default: callee allocates returned fixed/Bytes objects using module allocator (`__alloc`) or an ABI-declared allocator export, then returns pointer.
- Optional host-API pattern: caller-provided output buffer (out-param pointer + capacity/length rules) for specific host imports where avoiding callee allocation is needed. This is not the default language-level return convention.

#### Allocation failure and invalid output pointers
- Allocation failure MUST produce deterministic failure (stable error category; see §15). It MUST NOT return an invalid pointer.
- Returned pointer must be non-null, within memory bounds, and satisfy object size/layout rules.
- Host/runtime must validate returned object before use: bounds, fixed size, Bytes length >= 0, `4 + len` within bounds.
- Invalid output pointer/length is a deterministic ABI/runtime validation failure (`invalid-abi-data`), not silent acceptance.

### 13.2 Imported host functions
- Must declare ABI version and typed arg/result kinds.
- Host must validate pointer bounds, object lengths, and numeric ranges before use.
- v1 host imports use versioned module namespace (see §16). This document does not rename v0 imports.

### 13.3 ABI metadata requirements (locked)

The ABI v0 metadata remains based on `AbiValueKind` and `WasmVal::I32`. The compiler now has additive ABI v1 metadata scaffolding for the initial scalar U64 slice; a complete ABI v1 metadata implementation must express, in one canonical source:
- source-level arg kind (Int/Bool/U64/U256/Address/Bytes32/Bytes/String/Void as applicable)
- wasm carrier kind (`i32`, `i64`, `ptr`, `ptr_len` components)
- fixed object size (20/32) when applicable
- pointee/layout kind and version
- signedness/range/validation rules
- ABI version (`v0`/`v1`)
- source-callable vs runtime-only/internal import
- determinism/capability/profile availability

**Relationship to ABI v0 metadata:** v0 metadata remains valid and unchanged for v0 surfaces. v1 metadata is additive/versioned; v0 entries are not silently rewritten to v1 meanings. A metadata consumer must use ABI version to interpret kinds.

No existing ABI v0 metadata/signatures are changed by this design.

## 14. Memory and safety rules (locked)

- **Object layouts:** canonical fixed layouts for Address/Bytes32/U256; Bytes layout `{len:i32,data[len]}`.
- **Alignment:** minimum 4-byte allocator alignment.
- **Pointer validity:** must be within linear memory and satisfy type/size/layout rules. Null pointer (`0`) is **invalid** for ABI v1 object references by default. The v1 allocator MUST NOT return `0` for a valid object.
- **Length validation:** Address=20, Bytes32=32, U256=32 bytes; Bytes `len >= 0` and `4 + len` within bounds.
- **Pointer-range and length validation before dereference/copy:** runtimes/hosts MUST validate pointer, length, and computed end (`ptr + len` / `ptr + 4 + len`) with overflow-safe arithmetic before any memory read/write/copy.
- **Out-of-bounds behavior:** deterministic trap or deterministic runtime error class (profile-consistent); no silent wraparound.
- **Allocation failure:** deterministic failure (trap/error), never invalid pointer.
- **Memory growth / JS views:** only through allocator/runtime-defined safe path. JS typed-array/DataView views into WASM memory MUST be reacquired after `memory.grow()` (or any growth); previously retained views MUST NOT be assumed valid.
- **Ownership/lifetime:** borrowed views cannot outlive their valid memory and ownership scope. No garbage collection or automatic deallocation is promised.
- **Aliasing/overlapping copy:** explicit copy operations must use overlap-safe (memmove-like) semantics. Mutable aliasing/overlapping writes are forbidden unless a future API explicitly defines them.
- **Maximum Bytes length:** constrained by `len <= i32::MAX`, available linear memory, and overflow-safe `4 + len` calculation. Negative lengths are invalid.

## 15. Execution profile consistency and error equivalence (locked)

Applies to: open runtime, secure runtime, experimental contract runtime.

### 15.1 Semantic consistency
- Numeric/byte semantics MUST be identical for supported operations across profiles.
- Capability restrictions MAY differ (e.g., fs/network/web3/ai availability).
- Determinism classification MAY differ by import (host effect / nondeterministic / pure), but a deterministic operation MUST not produce different numeric/byte results by profile.
- Contract runtime remains experimental and MUST NOT be described as production blockchain VM status.
- Any profile-specific unsupported import must fail explicitly, not silently emulate different value semantics.

### 15.2 Error equivalence (locked)

Equivalent errors means: the same ABI-visible failure category is produced for the same invalid condition, even if surface text/host exception type differs.

| Category | Meaning | Profile/runtime surface may differ? | Must be equivalent? |
|---|---|---|---|
| `wasm-trap` | VM-level trap (e.g. unreachable, OOB, div/rem trap) | Yes (trap message text differs) | Yes: trap category/class equivalent |
| `compile-error` | compile-time rejection | N/A at runtime | Yes for same invalid source/ABI misuse detected at compile time |
| `runtime-error` | host API rejects invalid call/state | Yes (JS exception object/text differs) | Yes: stable error category required |
| `capability-denied` | operation denied by profile/capability policy | Yes (profile may deny differently by policy) | Yes as denial category; denial reason/capability name should be stable |
| `invalid-abi-data` | bad pointer/length/encoding/range/object layout | Yes | Yes: must be reported as invalid ABI data/validation failure category |
| `invalid-conversion` | explicit conversion/decode rejected (range/UTF-8/format) | Yes | Yes: stable category required |
| `allocation-failure` | allocator cannot satisfy request | Yes | Yes: deterministic allocation-failure category; no invalid pointer |

**Not required to be identical:** JavaScript exception class names, stack traces, wording, line formatting, host process exit text, raw WASM trap message strings.
**Required:** deterministic classification, no silent success, no fallback behavior that changes value semantics.

## 16. Versioning and migration (locked)

- **ABI v0 preservation:** keep as observed legacy baseline; no renames/removals/signature changes.
- **ABI v1 identification (locked):** require both authoritative WASM custom section `astrixa.abi` (ABI version + feature flags) and versioned import module namespace `astrixa:v1` for v1 imports. Optional sidecar manifest may mirror metadata but is informational, not authoritative.
- **Compatibility checks:** compiler emits/import metadata declares ABI version; runtime/loader validates custom section and import namespace set together.
- **Mixed-version rejection (locked):** no implicit mixed v0/v1 auto-adaptation for value representations. Unsupported, missing-when-required, ambiguous, or incompatible mixed-version declarations MUST fail explicitly. Mixed `env` legacy imports and `astrixa:v1` imports are allowed only for an explicitly declared compatibility shim set; otherwise fail explicitly.
- **No silent fallback (locked):** unsupported/ambiguous ABI version => explicit fail.
- **Migration from i32 handles to canonical objects:** explicit conversion/migration path only; no automatic reinterpretation of old i32 values as Address/Bytes32/U256/Bytes objects.
- **Existing source compatibility risks:** Int<->nominal type implicit compat removal, U256-as-i32 arithmetic removal, map/storage i32 assumptions, Astrixcoin examples/tests, ABI manifests.
- **Astrixcoin/storage migration:** requires explicit value encoding/versioned state schema for map/storage; old numeric-handle state cannot be silently reinterpreted as canonical bytes. Existing contract-state JSON migration must be versioned and tested.
- **ABI v0 storage normalization differences:** remain historical and must be handled explicitly during v1 migration.

## 17. Test mapping for ABI v1 implementation (partially implemented)

Compiler/runtime tests currently cover marker encoding and validation, ABI target plumbing, CLI marker output, and metadata scaffolding. The remaining mappings below are design requirements, not claims of complete runtime conformance.

| Category | ABI/runtime boundary | Future test mapping |
|---|---|---|
| ABI version identification | custom section/import namespace/loader | valid `astrixa.abi` + `astrixa:v1` accepted; v0 legacy accepted; missing/ambiguous marker rejected where required |
| Unsupported version rejection | loader/runtime startup | unsupported version fails explicitly; no fallback |
| Mixed-version import rejection | import validation | mixed incompatible v0/v1 imports/conventions rejected explicitly; declared shim set behavior tested |
| U256 internal/external encoding golden vectors | compiler lowering/codegen/runtime codec/storage | A (limb arithmetic) vs B (big-endian 32-byte object) round-trip; B/C/E fixed-width 32-byte big-endian vectors; zero/max/known values |
| Ethereum RPC quantity encoding vs fixed-width encoding | RPC/SDK adapter boundary | D minimal-hex quantity parse/emit vs C/E fixed-width 32-byte encoding; no conflation |
| U64 BigInt min/max/invalid input | JS host/runtime boundary & codec | 0, 2^64-1, negative, >2^64-1, non-integer, float, Number precision-loss cases rejected/handled per policy |
| U256 invalid range/serialization input | parser/codec/runtime boundary | negative, >2^256-1, invalid hex, wrong length, bad prefix |
| Address/Bytes32 invalid hex and length | parser/codec/host boundary | wrong length, non-hex, missing/extra chars, bad checksum presentation (if formatted), all-zero Address accepted |
| Bytes embedded-zero behavior across all runtime profiles | WASM memory/runtime host APIs open/secure/contract | embedded NUL preserved in Bytes; length-aware read/write/return; no C-string truncation |
| Empty Bytes representation | compiler/runtime/memory | len=0 valid; empty encode/decode/round-trip; no OOB read |
| Pointer validity and bounds | WASM memory/host validation | null/0 rejected, OOB, invalid fixed-object pointer, negative length rejected, overflow-safe end calc |
| Returned-object ownership and allocation failures | callee allocator/host | callee-allocated fixed/bytes return valid; alloc failure deterministic; invalid returned pointer/length rejected |
| Storage/map migration | contract state/runtime storage ABI | v0 numeric-handle state not reinterpreted; v1 canonical object encoding/versioned schema round-trip |
| Existing contract-state JSON migration | contract runner/CLI/SDK state files | legacy JSON read/migrate/reject rules explicit; no silent reinterpretation |
| No-implicit-truncation negative cases | typechecker/conversions/codegen | Int<->U64/U256, U256<->U64/Int, handle->byte-object forbidden implicit paths rejected |
| Optimized vs unoptimized parity | compiler opt + runtime | Int/U64/U256 arithmetic, Bytes/Address/Bytes32 equality/copy/conversion parity |
| Cross-profile consistency | open/secure/contract | same supported deterministic inputs => same value/result/error category |

## 18. ABI v0 impact statement

- ABI v0 files and semantics: **unchanged**.
- ABI v1 execution and host-import support remain unsupported; marker encoding and runtime identity validation are implemented as described in §20.
- No compiler/runtime source, tests, manifests, or ABI v0 metadata were changed as part of this design task.

## 19. Frozen decision summary

### Locked (normative for future ABI v1 implementation)
- U64: unsigned i64; add/sub/mul wrap mod 2^64; div/rem by zero trap.
- U256: unsigned 256-bit; add/sub/mul wrap mod 2^256; div/rem by zero trap.
- U256 external encoding: canonical fixed-width 32-byte big-endian; textual `0x` + 64 lowercase hex; D (Ethereum RPC quantity) is explicit adapter-only.
- U256 memory representation: ABI-visible 32-byte big-endian object; A uses 4x64 limbs internal-only.
- U256 limb ordering: limb0 least-significant, limb3 most-significant; explicit byte-to-limb/lime-to-byte conversion defined.
- Bytes ownership: borrowed read-only inputs; explicit overlap-safe copy; callee-allocated returns by default; no GC.
- Bytes layout: args `(ptr:i32,len:i32)`; returned/stored `ptr` to `{len:i32,data[len]}`; negative invalid; zero valid.
- Function returns: one WASM return value MVP; Int/Bool i32, U64 i64, fixed objects/Bytes i32 ptr.
- Conversions: explicit only; no implicit narrowing/truncation/reinterpretation; invalid checked conversions deterministic stable error category.
- Version negotiation: authoritative `astrixa.abi` custom section + `astrixa:v1` import namespace; validate both; reject unsupported/missing/ambiguous/mixed; no silent fallback.
- String migration: deferred; ABI v0 NUL-terminated UTF-8 String preserved.
- Bytes->String: UTF-8 validate and reject invalid sequences deterministically; lossy deferred.

### Deferred (explicit)
- Checked/saturating/non-trapping arithmetic APIs.
- WASM multi-value return optimization.
- Lossy UTF-8 conversion utility.
- Bytes capacity/growth header.
- Recoverable Result/option conversion ABI.

**Final status:** ABI v1 architecture is frozen. Compiler marker encoding and runtime identity validation are implemented; ABI v1 runtime execution and v1 host imports remain unsupported.

## 20. Step 4.6-E Runtime contract freeze (approved design; partial implementation)

This section records the frozen Step 4.6-E runtime-contract design decisions. The compiler emits the approved marker on ABI v1 binary output, and open/secure runtimes validate marker identity before rejecting ABI v1 execution as unsupported. The contract runner is ABI v0-only. ABI v0 behavior/output remain unchanged.

### 20.1 Approved marker and encoding (design-frozen)
- Authoritative ABI v1 marker: WASM custom section named `astrixa.abi`.
- Approved AXAB1 binary payload (format 1.0, abi 1.0 initially):
  - Fixed header (12 bytes): magic `AXAB1` (5), `format_major` u8 (1), `format_minor` u8 (0), `abi_major` u8 (1), `abi_minor` u8 (0), `flags` u8, `required_feature_count` u8 (`N`), `optional_feature_count` u8 (`M`).
  - Feature entries: `N` required then `M` optional, each 2 bytes `{feature_id:u8, feature_min_minor:u8}`.
  - Payload length = `12 + 2*N + 2*M`; fixed-width unsigned bytes only; no LEB128 inside payload; no trailing bytes.
- Complete WASM custom-section encoding: section id `0x00` + section_size (u32 LEB128, name encoding + payload) + name_len (u32 LEB128) + `astrixa.abi` bytes + payload.
- Validation: exactly one `astrixa.abi` section; reserved flag bits zero; `strict_known_required_only` (bit0) must be `1` for format 1.0; `feature_min_minor <= abi_minor`; no duplicate feature IDs; no required/optional overlap.
- Canonical feature registry: `spec/abi-conformance.v1.json` (no duplicate authoritative registries).

### 20.2 Version/import/feature policy (approved design-frozen)
- Feature IDs are globally stable and never reused.
- Unknown required features: reject. Unknown optional features: ignore for compatibility and must not enable behavior.
- Current implementation observation: the compiler emits only the exact `[1,6]` required / `[]` optional profile. Runtimes currently execute no ABI v1 profile and reject non-minimal profiles (including profiles with extra optional features) before instantiation; this does not enable unknown-feature behavior.
- Higher ABI major versions: reject. Higher ABI minor versions: reject by default. Unsupported format major/minor: reject.
- ABI v1 imports use namespace `astrixa:v1`; marker and namespace evidence are validated together.
- A valid v1 marker does **not** authorize legacy `env.*` imports. Legacy `env.*` imports in a v1-marked module are rejected unless a future explicit compatibility shim is declared. No shim exists.
- Mixed `env` + `astrixa:v1` without an explicitly declared shim: reject.
- Feature 7 (`deterministic_error_categories`) taxonomy is frozen (§15.2: seven categories, ABI-visible deterministic classification/equivalence, no silent success/fallback). **Feature 7 MUST NOT be declared as supported in an emitted ABI v1 marker/profile while InvalidConversion runtime transport is unresolved** (§20.5). Declaring Feature 7 requires the specified ABI-visible error-category transport/classification to be implemented for the declared scope (including `invalid-conversion` runtime transport when applicable). This gates support claims only; it does not weaken §15.2's final runtime conformance requirements.
- Initial U64 marker profile `u64_i64_slice_v1_minimal` (design-approved and emitted by the compiler): required feature IDs `[1,6]` (`i64_carrier`, `explicit_no_implicit_narrowing`), optional `[]`; Feature 8 (`v1_import_namespace_astrixa_v1`) is conditionally required only when `astrixa:v1` imports are present (not present in this slice); Features 2-5 not applicable to this slice; Feature 7 excluded from supported claims until unresolved condition is satisfied. Runtimes validate this profile's marker but reject its execution; InvalidConversion runtime transport remains unresolved.

### 20.3 External carrier detection and compatibility matrix (approved design-frozen)
Externally visible ABI carrier: any physical WASM type crossing an ABI boundary (imported/exported function params/results, imported/exported globals). ABI v1-only carrier detection includes externally visible `i64` (and future v1-only physical carriers declared by registry). Internal-only `i64` types not exposed at ABI boundaries are outside the ABI v0 type surface.

Invariant: a module with an externally visible v1-only ABI carrier must never be silently accepted as ABI v0 merely because marker or v1 imports are missing.

| Case | Result |
|---|---|
| No marker, no imports, no v1-only ABI carriers | Accept ABI v0 legacy |
| No marker, no imports, exported i64/U64 ABI carrier | Reject (`invalid-abi-data`) |
| No marker, legacy imports, no v1-only ABI carriers | Accept ABI v0 legacy |
| No marker, legacy imports, v1-only ABI carriers | Reject (`invalid-abi-data`) |
| No marker, `astrixa:v1` imports | Reject (`invalid-abi-data`, missing marker) |
| Valid v1 marker, no imports | Accept ABI v1 if version/features/profile ok |
| Valid v1 marker, `astrixa:v1` imports only | Accept ABI v1 if version/features/profile ok |
| Valid v1 marker, legacy `env.*` imports | Reject (`invalid-abi-data`, no shim) |
| Valid v1 marker, unknown namespaces | Reject (`invalid-abi-data`) |
| Duplicate/malformed/unsupported marker | Reject (`invalid-abi-data` or unsupported version/feature) |

Markerless modules containing internal-only i64 types are also rejected as outside the ABI v0 type surface.

### 20.4 Runtime/profile/JS boundary rules (approved design-frozen)
- Open and secure runtimes share ABI identity and marker validation rules; capability enforcement remains separate.
- Contract runner remains ABI v0-only and rejects v1 artifacts.
- JavaScript i64 boundaries use BigInt exclusively; JS Number for U64 is rejected (no coercion).
- U64 JSON representation uses canonical decimal strings; CLI uses exact decimal text.
- No `Number`/`parseInt`/bitwise coercion for U64.

### 20.5 Unresolved (explicit)
`InvalidConversion runtime transport: UNRESOLVED. Non-constant checked U64 conversions remain unavailable. Constant-fold-only conversions remain supported as currently implemented.`

No mutable-global sentinel, reserved-memory sentinel, or new host import is approved.
