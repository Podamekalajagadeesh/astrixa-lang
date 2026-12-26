# ABI v1 U64 JS ↔ WASM Boundary Specification (DESIGN ONLY — NOT IMPLEMENTED)

**Status:** Design/specification only. **ABI v1 is NOT supported/enabled by runtimes.**  
**Scope:** Defines the safe, deterministic boundary for ASTRIXA ABI v1 `U64` values across compiler ABI metadata, WASM i64 carriers, JS host/runtime APIs, CLI text, and JSON/RPC-style payloads.

## 0. Normative intent / non-goals

This document resolves the ABI v1 U64 boundary design questions. It does **not** implement runtime support.

Non-goals / constraints (locked for this task):
- Do not enable ABI v1 execution.
- Do not weaken ABI v0 or ABI validation.
- No host imports added.
- No runtime production code changes required by this document.
- Contract runner remains ABI v0-only.

Authoritative related design baseline: `spec/host-abi-v1-design.md` (§6 U64, §13, §15, §20.4). ABI v0 baseline: `spec/host-abi-v0.md`.

## 1. Grounding in current codebase (observed)

- ABI v0 is i32-only at the observed runtime ABI surface (`spec/host-abi-v0.md`); markerless modules with internal/external i64 surfaces are rejected by `runtime/wasm_abi_inspector.js` / `runtime/abi_validation.js`.
- `runtime/abi_validation.js` rejects ABI v1 markers/profiles for open/secure runtimes (`unsupported_runtime_profile`, `unsupported-abi-profile`) and rejects v1 for contract runner (`contract_runner_v1_unsupported`, ABI v0-only). This remains unchanged.
- Compiler already contains ABI-v1-gated U64/i64 internal scaffolding (IR i64 type, U64 const/load/ops, WASM i64 codegen) and ABI target selection (`compiler/src/abi.rs`, `compiler/src/ir.rs`, `compiler/src/codegen/wasm.rs`), but this is not runtime-enabled ABI v1 support.
- `runtime/run_contract.js` currently formats/parses `u64` as i32 (`parseIntish` uses `|0`/`Number`, `formatValueByType` returns `value|0`) — this is ABI v0-shaped behavior and must remain unchanged until an explicit ABI v1 contract-runtime design is implemented.
- No JS runtime currently accepts/returns U64 BigInt ABI values.

## 2. Canonical representation (locked)

Two domains exist and MUST NOT be conflated:

1. **Public ASTRIXA U64 value** — unsigned integer domain `0 <= x <= 2^64-1`. This is the only domain exposed by ASTRIXA APIs/JSON/CLI/SDK semantics.
2. **WebAssembly i64 carrier value** — signed two's-complement 64-bit value as seen by the WASM/JS i64 boundary. For values `>= 2^63`, the same 64-bit bit pattern appears as a negative JS BigInt when interpreted as signed i64.

| Layer | Representation | Notes |
|---|---|---|
| ASTRIXA language type | Public U64 unsigned integer | Domain: `0 <= x <= 2^64-1` |
| Compiler ABI metadata (v1) | `AbiV1LanguageType::U64`, scalar i64 carrier | Metadata scaffolding exists; not runtime-enabled |
| WASM value type/carrier | `i64` | Single WASM value; no linear-memory object |
| WASM bit pattern | 64-bit two's-complement bit pattern | Bit pattern is identical; signed/unsigned interpretation differs |
| JS host call argument (public API) | `BigInt` unsigned U64 only | `0n..18446744073709551615n`; no `Number`; no negative |
| JS value passed to WASM i64 import/export | `BigInt` i64 carrier | For `>=2^63`, this is a negative BigInt (signed i64 view) |
| JS host return (public API) | `BigInt` unsigned U64 only | Normalize carrier with `BigInt.asUintN(64, carrier)` before exposing |
| JSON / RPC / ABI text payload | Canonical unsigned decimal string | `"0"`, `"18446744073709551615"` |
| CLI argument/output (text) | Canonical unsigned decimal string | Optional explicit `0x...` only where an API declares hex input; output canonical decimal by default |
| Internal runtime arithmetic (future) | Unsigned 64-bit modulo `2^64` | As locked in host-abi-v1-design §6 |

## 3. Design questions (resolved)

### Q1. How does JavaScript supply U64 values without precision loss?
JS supplies public U64 as unsigned `BigInt` (e.g. `0n`, `18446744073709551615n`). The runtime validates the public value (`typeof === "bigint"`, `0n <= v <= 2^64-1`) **before** any WASM boundary conversion. For the WASM i64 carrier it then uses `BigInt.asIntN(64, v)`; values `>= 2^63` become negative signed-i64 BigInt carriers (same bit pattern), which is expected at the carrier layer only.

### Q2. Public API accepts BigInt, decimal strings, or both?
**Both, by surface (explicitly separated):**

| Surface | Accepted input | Rationale |
|---|---|---|
| JS/WASM direct host binding (in-process function call) | `BigInt` only | Matches WebAssembly JS API i64 handling; avoids ambiguous coercion |
| JSON/RPC/object payloads | Canonical decimal string only (`"0"`..`"18446744073709551615"`) | JSON has no BigInt; avoids JS number precision loss |
| CLI args / human text config | Decimal string; `0x` unsigned hex string only when the specific command schema declares hex accepted | Deterministic parsing; explicit |
| JS SDK convenience layer (future, non-ABI-core) | May accept `BigInt` or decimal string, then normalizes to canonical form | Convenience only; normalization must be explicit and return/throw deterministic errors |

ABI-core/runtime boundary itself is strict: no mixed implicit acceptance inside a single field kind.

### Q3. How are U64 values returned to JavaScript?
- Direct WASM export return (ABI v1 function returning U64): JS observes an i64 carrier `BigInt` (signed two's-complement view). The ASTRIXA boundary MUST normalize it with `BigInt.asUintN(64, carrier)` before exposing it as a public U64.
- Host API wrappers that expose structured results: return normalized unsigned `BigInt` (`0n..2^64-1n`) for in-memory JS APIs.
- JSON/RPC/CLI serializers: return canonical unsigned decimal string from the normalized value. Never JSON number. Never expose a negative carrier as a public U64.

### Q4. How do JSON-based RPC and CLI interfaces represent U64 without JSON BigInt failures?
- JSON: represent U64 as a JSON string containing canonical unsigned decimal digits. Example: `{"gas": "1000000"}`.
- No JSON number for U64 fields. No BigInt literal in JSON.
- CLI: accept/print decimal text (`18446744073709551615`). Reject quoted/non-quoted numeric forms that would pass through JS Number parsing before validation.
- RPC adapters that currently use `parseIntish`/`|0` for `u64` are ABI v0-shaped and must gain an explicit v1 path (future implementation) that does not reuse i32 truncation.

### Q5. How do unsigned U64 values map onto WebAssembly i64 carriers?
- ABI v1 U64 is carried as one WASM `i64` value (a 64-bit bit pattern). The public ASTRIXA value domain remains unsigned U64.
- **Public U64 -> i64 carrier (before passing to WASM/import boundary):** first validate the public value is a BigInt in `0n..18446744073709551615n` (reject negative/overflow/non-BigInt). Then convert with `BigInt.asIntN(64, value)`.
  - For `0n..9223372036854775807n` (`2^63-1`) the carrier is the same BigInt value.
  - For `9223372036854775808n..18446744073709551615n` (`2^63..2^64-1`) the carrier is a **negative** signed-i64 BigInt with the same bit pattern (this is expected, not an error).
- **i64 carrier -> public U64 (after receiving from WASM/export/host i64 result):** normalize with `BigInt.asUintN(64, carrier)` and expose the resulting unsigned U64 BigInt (or decimal string on JSON/CLI surfaces).
- A negative BigInt is valid only as an *internal signed-i64 carrier representation* produced/observed at the WASM i64 boundary; it is **never** valid as a public ASTRIXA U64 input.

| Public U64 value | `BigInt.asIntN(64, u64)` carrier passed to WASM i64 | `BigInt.asUintN(64, carrier)` normalized public U64 |
|---:|---:|---:|
| `0n` | `0n` | `0n` |
| `1n` | `1n` | `1n` |
| `9223372036854775807n` (`2^63-1`) | `9223372036854775807n` | `9223372036854775807n` |
| `9223372036854775808n` (`2^63`) | `-9223372036854775808n` | `9223372036854775808n` |
| `18446744073709551615n` (`2^64-1`) | `-1n` | `18446744073709551615n` |

JS WebAssembly API i64 values are BigInt and may be represented as signed i64 carriers. ASTRIXA's public U64 validation/normalization rules above are mandatory; no raw signed carrier may bypass them.

### Q6. How are values above `2^63 - 1` handled?
They are valid public U64 values. Before crossing into WASM they are validated as unsigned U64 then converted with `BigInt.asIntN(64, value)`, which yields a negative signed-i64 BigInt carrier for this range (expected). After crossing out of WASM they are normalized with `BigInt.asUintN(64, value)` back to the unsigned public U64 domain. They are **not** rejected, **not** clamped, **not** converted to JS Number, and **not** exposed as negative public values. Any textual/JSON form uses the canonical unsigned decimal string.

### Q7. How are negative values, overflow, invalid strings, and unsafe JS Numbers rejected?
All rejected deterministically with stable error category `invalid-abi-data` (or `invalid-conversion` for explicit conversion APIs).

**Strict public-U64 validation (required before any U64->i64 carrier conversion):**
1. Accept only `typeof value === "bigint"` (for JS API input). JS `Number` is always rejected, even `1` or `0`.
2. Reject if `value < 0n` (negative public U64 is invalid).
3. Reject if `value > 18446744073709551615n` (`2^64-1`, overflow).
4. Only after steps 1-3 pass may the value be converted with `BigInt.asIntN(64, value)` for the WASM i64 carrier.

This means `-1n` is rejected as a public U64 input even though `-1n` is a valid signed-i64 carrier bit pattern for `2^64-1`. The public domain and carrier domain are distinct.

| Case | Reject? | Rule |
|---|---|---|
| Negative BigInt (`-1n`) as public U64 input | Yes | U64 domain is unsigned; reject before `asIntN` |
| BigInt > `2^64-1` | Yes | overflow/range; reject before `asIntN` |
| JS Number (any, including `1`, `2^63`) | Yes at U64 ABI boundary | unsafe carrier; no precision guarantee / no coercion |
| Decimal string with sign (`-1`, `+1`) | Yes | canonical unsigned decimal only (`+` not allowed unless explicitly relaxed by non-ABI parser; ABI-core rejects) |
| Decimal string with leading zeros (`"01"`) except `"0"` | Yes for canonical serializer/parser | canonical form required |
| Empty string | Yes | invalid |
| Hex without explicit API opt-in | Yes | avoid ambiguous encoding |
| `0x` hex when allowed | Must be unsigned, full-range checked, no sign | canonical hex normalization rules apply where declared |
| Float/NaN/Infinity | Yes | non-integer |
| String with whitespace/trailing junk (`"1 "`, `"1_000"`) | Yes | strict parse |
| Overflowing decimal (`"18446744073709551616"`) | Yes | range |

No silent truncation, no `Number()` coercion, no `parseInt`, no bitwise `|0`/`>>>0` for U64. Do not use `BigInt.asUintN(64, x)` to "sanitize" an unvalidated public input (it would silently map negatives/overflow into range).

### Q8. How do host functions receive and return U64?
For future ABI v1 host imports/exports (none added now):
- WASM import signature: U64 param/result is `i64`.
- **Host import receiving U64 (WASM -> JS host import arg):** JS receives an i64 carrier BigInt from WASM. The wrapper MUST normalize with `BigInt.asUintN(64, carrier)` before using it as a public U64 value. (The carrier may be negative for values `>=2^63`; normalization is required, not rejection.)
- **Host import returning U64 (JS -> WASM i64 result):** the host produces a public U64 value, validates it as unsigned `0n..2^64-1n` (`typeof bigint`, not negative, not overflow), then converts with `BigInt.asIntN(64, value)` to the i64 carrier BigInt returned to WASM.
- **Export call argument (JS -> WASM export param):** validate public U64 input, then `BigInt.asIntN(64, value)` for the i64 carrier.
- **Export return (WASM -> JS):** receive i64 carrier BigInt, normalize with `BigInt.asUintN(64, carrier)`, expose as public U64.
- No host import is added by this design. Any future host function requires explicit ABI v1 metadata, marker/profile support, and validation updates.

### Q9. How are errors represented consistently?
- Validation/conversion boundary failures: stable ABI error category `invalid-abi-data` (malformed/range/type/encoding) or `invalid-conversion` (explicit conversion API failure), per `spec/host-abi-v1-design.md` §15.2.
- Unsupported ABI v1 runtime/profile/module shape: existing runtime rejection categories/codes remain (`AbiValidationError` with `unsupported-abi-version` / `unsupported-abi-profile` / `runtime-error` as currently emitted by `runtime/abi_validation.js`); do not weaken.
- WASM traps (div/rem by zero, unreachable) remain `wasm-trap`.
- No silent fallback to Number, no silent clamp/wrap at boundary.

### Q10. How does the design preserve ABI v0 compatibility?
- ABI v0 remains default and unchanged.
- U64/i64 external ABI carriers remain rejected for markerless modules (existing inspector/validator behavior).
- ABI v1 marker/profile remains rejected by runtimes until explicitly implemented.
- No existing v0 import names/signatures/behavior change.
- Contract runner remains ABI v0-only.
- Existing `u64` formatting in `run_contract.js` is not treated as ABI v1 U64 support; it is legacy i32-shaped MVP behavior and must be version-gated/migrated explicitly in a future implementation.

## 4. Input/output conversion tables

### 4.1 Input conversion (external -> runtime/WASM U64)

Validation happens on the **public U64** value first. Only a validated public U64 is converted to an i64 carrier via `BigInt.asIntN(64, value)`.

| Source | Example | Accepted? | Public U64 | i64 carrier (`BigInt.asIntN(64, u64)`) / action |
|---|---|---:|---:|---:|
| JS BigInt | `0n` | Yes | `0n` | `0n` |
| JS BigInt | `1n` | Yes | `1n` | `1n` |
| JS BigInt | `9223372036854775807n` (`2^63-1`) | Yes | `9223372036854775807n` | `9223372036854775807n` |
| JS BigInt | `9223372036854775808n` (`2^63`) | Yes | `9223372036854775808n` | `-9223372036854775808n` (signed carrier; expected) |
| JS BigInt | `18446744073709551615n` (`2^64-1`) | Yes | `18446744073709551615n` | `-1n` (signed carrier; expected) |
| JS BigInt | `-1n` | No | — | `invalid-abi-data` (negative public U64) |
| JS BigInt | `18446744073709551616n` (`2^64`) | No | — | `invalid-abi-data` (overflow) |
| JS Number | `1` | No | — | `invalid-abi-data` (unsafe JS Number carrier) |
| JS Number | `9007199254740993` | No | — | `invalid-abi-data` (unsafe/non-exact) |
| JSON string | `"0"` | Yes | `0n` | `0n` |
| JSON string | `"18446744073709551615"` | Yes | `18446744073709551615n` | `-1n` |
| JSON string | `"01"` | No | — | `invalid-abi-data` (non-canonical) |
| JSON string | `"-1"` | No | — | `invalid-abi-data` (negative/sign) |
| JSON string | `"18446744073709551616"` | No | — | `invalid-abi-data` (overflow) |
| JSON string | `"0x1"` | No by default | — | `invalid-abi-data` unless API explicitly enables hex |
| JSON number | `1` | No | — | `invalid-abi-data` (JSON number forbidden for U64) |
| CLI text | `0` | Yes | `0n` | `0n` |
| CLI text | `0xFFFFFFFFFFFFFFFF` | Only if API declares hex | `18446744073709551615n` | `-1n` |
| Empty / whitespace / junk | `" 1"`, `"1 "`, `"1_000"` | No | — | `invalid-abi-data` |

### 4.2 Output conversion (U64 runtime/WASM -> external)

Normalization rule for any WASM/host i64 carrier BigInt `c`: `public = BigInt.asUintN(64, c)`. This MUST be applied before exposing a value as public U64.

| i64 carrier observed (signed BigInt) | `BigInt.asUintN(64, carrier)` public U64 | JSON/CLI canonical text |
|---:|---:|---:|
| `0n` | `0n` | `"0"` |
| `1n` | `1n` | `"1"` |
| `9223372036854775807n` | `9223372036854775807n` | `"9223372036854775807"` |
| `-9223372036854775808n` | `9223372036854775808n` (`2^63`) | `"9223372036854775808"` |
| `-1n` | `18446744073709551615n` (`2^64-1`) | `"18446744073709551615"` |

Targets:
- JS BigInt API: return normalized unsigned BigInt (`0n..2^64-1n`) only.
- JSON: canonical unsigned decimal string.
- CLI/text: canonical unsigned decimal string (no leading zeros).
- Debug/log (internal): decimal preferred; may include labeled hex auxiliary, but canonical ABI output remains decimal.

## 5. Range and overflow rules

- Valid domain: `[0, 2^64-1]`.
- Constants/literals (compile-time): out-of-range or negative is a compile error.
- Runtime boundary parse/validation: out-of-range/negative/malformed is `invalid-abi-data`.
- Explicit conversion into U64: range-checked; failure is `invalid-conversion`.
- Explicit conversion from U64 to narrower type (e.g. Int): checked; overflow is `invalid-conversion`.
- U64 arithmetic semantics (when implemented per ABI v1 design): add/sub/mul wrap modulo `2^64`; div/rem by zero trap (`wasm-trap`). No silent widening/narrowing.
- No boundary operation may use JS Number arithmetic for U64 normalization.

## 6. Host-function examples (future ABI v1; illustrative only)

> Illustrative only. No host imports are added now. Any real addition requires ABI metadata + validator + runtime profile support.

### 6.1 Host import receiving and returning U64

WASM import (conceptual): `astrixa:v1.clock_u64() -> i64` or domain-specific U64 import; signature uses i64 carrier.

```js
// FUTURE illustrative host import (NOT implemented)
function clock_u64() {
  const v = 1735689600000n; // obtained from a deterministic source in a deterministic profile
  assertU64BigInt(v);        // typeof bigint, 0n..2^64-1n
  return v;                  // BigInt returned to WASM i64 result
}
```

### 6.2 Host wrapper calling an exported ABI v1 function

```js
// FUTURE illustrative wrapper (NOT implemented)
function callAddU64(wasmExports, a, b) {
  const aa = parseU64Input(a); // BigInt or decimal string depending on surface
  const bb = parseU64Input(b);
  const out = wasmExports.add_u64(aa, bb); // returns BigInt
  assertU64BigInt(out);
  return out; // JS API: BigInt; JSON API would stringify decimal
}
```

### 6.3 JSON/RPC payload shape

```json
{
  "method": "transfer",
  "args": {
    "amount_u64": "9223372036854775808",
    "fee_u64": "1"
  }
}
```

Invalid payload examples: `{"amount_u64": 1}`, `{"amount_u64": "01"}`, `{"amount_u64": "-1"}`.

## 7. Error taxonomy and failure behavior

| Condition | Category/code (design) | Behavior |
|---|---|---|
| JS Number supplied where U64 expected | `invalid-abi-data` | Reject before call/export binding |
| BigInt negative or >2^64-1 | `invalid-abi-data` | Reject |
| Malformed decimal/hex string | `invalid-abi-data` | Reject; no partial parse |
| JSON number used for U64 | `invalid-abi-data` | Reject |
| Explicit conversion overflow (e.g. U64->Int) | `invalid-conversion` | Deterministic failure; no truncation |
| U64 div/rem by zero (runtime op, future) | `wasm-trap` | Deterministic trap |
| ABI v1 marker/profile on current runtimes | existing validator codes (`unsupported-abi-profile` / `unsupported-abi-version` / runtime-error mapping) | Reject at validation/load boundary (current behavior) |
| Markerless module exposing i64 carrier | `AbiValidationError` invalid-ABI-data / rejection path | Reject (current behavior) |
| Contract runner receives ABI v1 artifact | `unsupported-abi-version` / contract-runner-v1-unsupported | Reject (current behavior) |

Failure behavior rule: fail closed, no fallback, no coercion, no best-effort parse.

## 8. Test-vector proposals (for future implementation)

### 8.1 Canonical valid vectors (public U64 domain)

| Vector ID | Public U64 | JS BigInt input (public) | WASM i64 carrier (`BigInt.asIntN(64,u64)`) | Carrier bit pattern | JSON/CLI canonical text | Expected |
|---|---:|---:|---:|---:|---:|---|
| U64-0 | `0` | `0n` | `0n` | `0x0000000000000000` | `"0"` | accept |
| U64-1 | `1` | `1n` | `1n` | `0x0000000000000001` | `"1"` | accept |
| U64-MAX-I63 | `2^63-1` (`9223372036854775807`) | `9223372036854775807n` | `9223372036854775807n` | `0x7fffffffffffffff` | `"9223372036854775807"` | accept |
| U64-2POW63 | `2^63` (`9223372036854775808`) | `9223372036854775808n` | `-9223372036854775808n` (negative signed carrier; expected) | `0x8000000000000000` | `"9223372036854775808"` | accept; public value stays unsigned |
| U64-MAX | `2^64-1` (`18446744073709551615`) | `18446744073709551615n` | `-1n` (negative signed carrier; expected) | `0xffffffffffffffff` | `"18446744073709551615"` | accept; public value stays unsigned |

### 8.1a Carrier conversion / round-trip (normative)

Conversion formulas (the only allowed boundary conversions):

```js
// PUBLIC U64 -> WASM i64 carrier (only after strict public validation)
function u64ToI64Carrier(value) {
  if (typeof value !== "bigint") throw invalidAbiData("u64 must be bigint");
  if (value < 0n || value > 0xffff_ffff_ffff_ffffn) throw invalidAbiData("u64 out of range");
  return BigInt.asIntN(64, value); // may be negative for >= 2^63
}

// WASM i64 carrier -> PUBLIC U64 (normalize before exposing)
function i64CarrierToU64(carrier) {
  if (typeof carrier !== "bigint") throw invalidAbiData("i64 carrier must be bigint");
  // asUintN normalizes signed two's-complement carrier to unsigned U64 domain
  return BigInt.asUintN(64, carrier);
}
```

Round-trip requirement: `i64CarrierToU64(u64ToI64Carrier(u)) === u` for every valid public U64 `u`.

Computed round-trip vectors (Node BigInt, verified):

| Public U64 `u` | `asIntN(64,u)` carrier (signed) | `asUintN(64,carrier)` back | Round-trip |
|---:|---:|---:|---:|
| `0n` | `0n` | `0n` | true |
| `1n` | `1n` | `1n` | true |
| `9223372036854775807n` (`2^63-1`) | `9223372036854775807n` | `9223372036854775807n` | true |
| `9223372036854775808n` (`2^63`) | `-9223372036854775808n` | `9223372036854775808n` | true |
| `18446744073709551615n` (`2^64-1`) | `-1n` | `18446744073709551615n` | true |

Negative carrier normalization (WASM-returned signed carriers -> public U64):

| i64 carrier (signed) | `asUintN(64,carrier)` public U64 | Notes |
|---:|---:|---|
| `-1n` | `18446744073709551615n` | valid carrier; public U64 is max |
| `-2n` | `18446744073709551614n` | valid carrier |
| `-9223372036854775808n` | `9223372036854775808n` | valid carrier (`2^63`) |

### 8.2 Invalid public-input vectors (must be rejected before carrier conversion)

| Vector ID | Input | Surface | Expected | Reason |
|---|---|---|---|---|
| U64-NUM-1 | `1` (Number) | JS boundary | reject `invalid-abi-data` | JS Number forbidden |
| U64-NUM-MAXSAFE | `9007199254740991` (Number) | JS boundary | reject `invalid-abi-data` | JS Number forbidden |
| U64-NUM-2POW63 | `9223372036854775808` (Number literal) | JS boundary | reject `invalid-abi-data` | JS Number forbidden / imprecise |
| U64-BIGINT-NEG1 | `-1n` | JS public U64 input | reject `invalid-abi-data` | negative public U64 (even though valid i64 carrier bit pattern) |
| U64-BIGINT-NEG2 | `-9223372036854775808n` | JS public U64 input | reject `invalid-abi-data` | negative public U64 |
| U64-BIGINT-OVER | `18446744073709551616n` (`2^64`) | JS public U64 input | reject `invalid-abi-data` | overflow |
| U64-JSON-NUM | `1` | JSON | reject `invalid-abi-data` | JSON number forbidden for U64 |
| U64-STR-NEG | `"-1"` | JSON/CLI | reject `invalid-abi-data` | sign/negative |
| U64-STR-PLUS | `"+1"` | JSON/CLI | reject `invalid-abi-data` | non-canonical sign |
| U64-STR-LEAD0 | `"01"` | JSON/CLI | reject `invalid-abi-data` | non-canonical |
| U64-STR-EMPTY | `""` | JSON/CLI | reject `invalid-abi-data` | malformed |
| U64-STR-JUNK | `"1 "` | JSON/CLI | reject `invalid-abi-data` | malformed |
| U64-STR-OVER | `"18446744073709551616"` | JSON/CLI | reject `invalid-abi-data` | overflow |
| U64-HEX-NOPREFIX-DECL | `"ffffffffffffffff"` | CLI/API not declaring hex | reject `invalid-abi-data` | encoding not declared |
| U64-FLOAT | `1.0` / `"1.0"` | JS/JSON | reject `invalid-abi-data` | non-integer / wrong type |

### 8.3 Round-trip / boundary tests (future runtime tests)

- Public U64 BigInt -> strict validate -> `BigInt.asIntN(64,u64)` carrier -> WASM/export boundary -> `BigInt.asUintN(64,carrier)` -> public U64 BigInt, for all vectors in §8.1.
- Negative-carrier normalization: simulated WASM-returned carriers `-1n`, `-2n`, `-9223372036854775808n` normalize to `18446744073709551615n`, `18446744073709551614n`, `9223372036854775808n` and are accepted as normalized public outputs.
- Negative public input rejection: `-1n`/negative strings rejected before `asIntN` (never sanitized via `asUintN`).
- JSON decimal string -> parsed public U64 -> JSON decimal string canonical round trip.
- CLI decimal text parse/format round trip.
- `2^63` and `2^64-1` must round-trip exactly (the signed-carrier/precision-loss cases).

### 8.4 Arithmetic boundary vectors (future, when U64 ops enabled)

| Case | Expected |
|---|---|
| `2^64-1 + 1` | wraps to `0` (mod 2^64) |
| `0 - 1` | wraps to `2^64-1` |
| `2^63 * 2` | wraps to `0` |
| `x / 0` | `wasm-trap` |
| `x % 0` | `wasm-trap` |

## 9. Compatibility and migration analysis

### 9.1 ABI v0 compatibility

- Preserved. No v0 signature/name/behavior changes.
- Markerless modules remain the ABI v0 path; i64 carriers remain rejected there.
- Existing runtimes continue to reject ABI v1 markers/profiles.

### 9.2 Contract runner migration risk

`runtime/run_contract.js` currently treats `u64` as i32 (`parseIntish`/`formatValueByType`). This is unsafe for real U64 values but is existing ABI-v0-shaped behavior. Migration must be explicit:
- Add a v1-aware argument parser/formatter only behind ABI v1 support.
- Do not silently change ABI v0 contract-runner numeric parsing.
- Keep contract runner ABI v0-only until a dedicated v1 contract profile is designed/approved.

### 9.3 JS API migration risk

Current JS host APIs do not expose U64. Introducing U64 requires:
- BigInt-aware validation helpers.
- Explicit JSON/string serialization policy (no JSON numbers).
- Clear separation between legacy i32 paths and v1 i64/U64 paths.

### 9.4 Tooling/SDK risk

SDKs must avoid `Number()`, `parseInt()`, `|0`, `>>>0`, and JSON numeric parsing for U64 fields. Use BigInt parsing/formatting or decimal-string passthrough.

### 9.5 Security/determinism risk

Accepting JS Number for U64 would cause silent precision loss above 2^53-1 and nondeterministic/incorrect state transitions. The boundary must fail closed.

## 10. Rejected alternatives

| Alternative | Why rejected |
|---|---|
| Accept JS Number for U64 | Loses integer precision above 2^53-1; silent corruption |
| Use JSON numbers for U64 | JSON parsers/JS runtimes lose precision; BigInt JSON not portable |
| Coerce Number -> BigInt implicitly | Hides caller bugs and precision loss already incurred |
| Use `parseInt`/`|0`/bitwise ops | Truncates to 32-bit or float64 integer domain |
| Encode U64 as signed decimal i64 only (`-1` for 2^64-1) | Confusing, error-prone at API boundary; not canonical U64 domain |
| Split U64 into two i32 params/results in v1 | Unnecessary ABI complexity; WASM/JS support i64 BigInt carrier |
| Pass U64 as linear-memory object | Unnecessary for scalar fixed-width value; i64 carrier is simpler and deterministic |
| Accept hex by default everywhere | Ambiguous without schema declaration; can conflict with decimal parsing |
| Silent clamp/wrap on overflow | Violates no-silent-truncation/overflow rule |
| Enable runtime v1 support as part of design | Violates task constraints; runtime/validator still reject v1 |

## 11. Unresolved decisions (explicit)

1. **Runtime transport for invalid U64 conversion failures (non-constant):** remains unresolved (same as host-abi-v1-design §20.5). No mutable-global sentinel, reserved-memory sentinel, or new host import approved.
2. **Hex acceptance policy per API surface:** default decimal-only is recommended; which specific CLI/RPC fields may opt into `0x` hex needs per-API schema declarations.
3. **Canonical hex formatting when hex is explicitly enabled:** whether lowercase/uppercase accepted on input and whether output is fixed-width 16-hex-char vs minimal (decimal remains canonical default).
4. **Contract runner v1 profile:** contract runner is ABI v0-only; a future v1-capable contract ABI/profile (and its gas/state/context U64 encoding) is not designed/approved.
5. **ABI v1 export invocation model in `run.js`/`run_secure.js`:** how CLI selects/typed-passes arguments for U64 exports (beyond "main returns i32" current path) is not implemented.
6. **Host import namespace/profile for U64-bearing imports:** no `astrixa:v1` imports are supported; any future import set needs explicit profile/metadata.
7. **SDK normalization API shape:** convenience acceptance of decimal string in JS SDK vs strict BigInt-only is an SDK-layer choice; ABI-core must remain strict.
8. **Enforcement location for carrier conversion/normalization:** The spec locks the rules (`u64ToI64Carrier` validates public unsigned U64 then `BigInt.asIntN(64)`, `i64CarrierToU64` normalizes with `BigInt.asUintN(64)`). Whether enforcement lives in hand-written runtime wrappers, generated shims, or both is an implementation-time choice; both layers must not bypass validation.

## 12. Implementation milestone (next, when explicitly approved)

1. Add JS U64 boundary helpers (BigInt/range/decimal-string validation, canonical formatting) with unit tests for all vectors in §8 (no runtime ABI enablement).
2. Add CLI/JSON argument decoding tests proving no Number/parseInt/bitwise coercion for U64 paths.
3. Wire U64 param/return marshaling only for explicitly ABI-v1-marked modules behind a still-closed runtime gate, then enable one approved v1 profile after validator/runtime/profile tests pass.
4. Keep `run_contract.js` ABI v0-only unless/until a separate v1 contract profile is approved; migrate its `u64` handling only under that profile.
5. Add conformance tests for markerless-i64 rejection, v1-marker rejection (current), and future accepted v1 U64 profile cases.

**No claim of ABI v1 support is made by this document.**
