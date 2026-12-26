# Host ABI v0 (Legacy Baseline, Observed)

## 1. Status
- **ABI v0 is a documented legacy baseline, not a correctness guarantee.**
- This document records observed behavior from compiler/runtime code and labels mismatches/risks.
- M1 does **not** change ABI names, signatures, runtime behavior, or semantics.

## 2. Canonical evidence sources
- Compiler builtin registry: `compiler/src/stdlib.rs` (`STDLIB_FUNCTIONS`, `builtin_arg_kind`, `uncallable_builtin`)
- Compiler import selection/signatures: `compiler/src/codegen/wasm.rs` (`collect_stdlib_imports`, `generate_import`)
- Open app runtime: `runtime/run.js`
- Secure app runtime: `runtime/run_secure.js`
- Experimental contract runner: `runtime/run_contract.js`
- AI/Web3 provider behavior: `runtime/ai_provider.js`, `runtime/web3_provider.js`

## 3. Count categories (provisional until automated parity checks)
Manual counts are provisional. M1 requires future automated checks to derive counts from code.

**Counting method (reproducible, source-based):**
- Registry count: `grep`/manual count of `name:` entries in `compiler/src/stdlib.rs` `STDLIB_FUNCTIONS` (39 entries).
- Callable/uncallable: `uncallable_builtin` in `compiler/src/stdlib.rs` marks `web3.verify` only.
- Generated WASM import symbols: unique source->import cases in `compiler/src/codegen/wasm.rs::generate_import` match (39 cases). This is **not** "match arms = unique symbols" by assumption; the list was inspected and each case emits one import symbol (or one of two print/println text/int symbols selected elsewhere). `print`/`println` source builtins map to `print_text`/`print_int` or `println_text`/`println_int` in codegen call sites; `string_eq` is an internal codegen import with no `STDLIB_FUNCTIONS` entry.
- Runtime import keys: top-level keys in each runtime `env` object were extracted from source (`runtime/run.js` env: 38 keys; `runtime/run_secure.js` env: 39 keys; `runtime/run_contract.js` env: 35 keys). Counts are key counts, not capability counts.

| Category | Observed count (verified by source inspection) | Evidence |
|---|---:|---|
| Compiler registry entries (`STDLIB_FUNCTIONS`) | 39 | `compiler/src/stdlib.rs` |
| Callable source builtins (registry minus uncallable) | 38 callable, 1 uncallable (`web3.verify`) | `uncallable_builtin` in `compiler/src/stdlib.rs` |
| Generated WASM import symbol cases (`env.*`, codegen map) | 39 cases / 39 unique import names in map | `compiler/src/codegen/wasm.rs::generate_import` (`print_text/int`, `println_text/int`, `string_eq`, plus 34 others) |
| Open app runtime import keys (`runtime/run.js`) | 38 | `astrixaStdlib.env` keys; includes legacy `print/println` and also contract-hook/storage/gas/emit imports |
| Secure app runtime import keys (`runtime/run_secure.js`) | 39 | `astrixaStdlib.env` keys; includes `fs_read/write/delete`, `input` (capability-gated), and contract-hook/storage/gas/emit imports; excludes legacy numeric `print/println` |
| Experimental contract-runner import keys (`runtime/run_contract.js`) | 35 | `env` object; includes contract hooks plus selected core/math/crypto/AI/web3 helper imports and `exit/input/sleep` |
| Contract-hook import names (codegen/runtime-observed) | 10 (`require,assert,revert,emit,storage_get,storage_set,storage_map_get,storage_map_set,gas_left,gas_charge`) | `codegen/wasm.rs` + runtime envs; availability differs by runtime (see inventory) |

## 4. ABI v0 common conventions (observed)
- WASM import module: `env`.
- Memory: exported by module (`memory`) and read by hosts after instantiation.
- Strings: `i32` pointer to NUL-terminated bytes in linear memory (observed in app runtimes and codegen comments).
- Host-returned strings: allocated through exported `__alloc` when available; fallback cursor exists for pre-export modules.
- `panic` signature is `(i32)` pointer to NUL-terminated message.
- `string_eq` is an internal/host-supported import used by codegen for string comparisons (not a source-level stdlib registry function).

## 5. Legacy baseline inventory (observed)

Status labels: `supported`, `legacy-compatible`, `unsupported`, `inconsistent`, `approximate`, `unsafe-for-deterministic/crypto`, `experimental`, `stub`.

Notes:
- **Registry/codegen columns** are source-verified. **Runtime columns** describe observed env-key presence and observed implementation shape; they are not proof of end-to-end reachability from every compiler path.
- `run.js`/`run_secure.js` expose some contract-hook imports (`gas_left/gas_charge/emit/storage_*`) as observed runtime hooks; this does **not** imply production contract support or a complete contract runtime.
- `require`/`assert`/`revert` are registry entries but no matching `generate_import` case was found and no matching runtime env key was found in inspected runtimes (unresolved; do not claim import availability without source evidence).

| Source name | Registry | Callable from source | Codegen import case / emitted import (env) | Open app (`run.js`) | Secure app (`run_secure.js`) | Contract runner (`run_contract.js`) | Observed behavior / notes | Status |
|---|---|---|---|---|---|---|---|---|
| `print` | yes | yes | maps to `print_text` or `print_int` (type-directed) | `print_text`/`print_int` yes; legacy `print` also present | `print_text`/`print_int` yes (`io.print`); no legacy `print` | `print_text`/`print_int` yes | output to stdout; split by arg type | supported (legacy split) |
| `println` | yes | yes | maps to `println_text` or `println_int` | `println_text`/`println_int` yes; legacy `println` also present | `println_text`/`println_int` yes (`io.print`); no legacy `println` | `println_text`/`println_int` yes | output + newline | supported (legacy split) |
| `input` | yes | yes (registry callable) | `input` `()->i32` | present; warns and returns `0` | present; requires `io.input` then returns `0` (default caps deny) | present; returns `0` | stubbed everywhere observed; secure path is capability-gated before stub return | unsupported/stubbed |
| `len` | yes | yes | `len` `(i32)->i32` | present | present | present | C-string byte/NUL scan over memory; arrays may be lowered directly by compiler (not host import) | supported (text/bytes path) |
| `panic` | yes | yes | `panic` `(i32)->()` | present | present (ungated) | present | terminates/throws with message | supported |
| `exit` | yes | yes | `exit` `(i32)->()` | present | present (`process.exit` capability required) | present (`process.exit`) | host process exit | legacy-compatible |
| `abs` | yes | yes | `abs` `(i32)->i32` | present | present | present | integer abs | supported |
| `pow` | yes | yes | `pow` `(i32,i32)->i32` | present | present | present | integer/JS pow coerced to i32 | supported |
| `sqrt` | yes | yes | `sqrt` `(i32)->i32` | present | present | present | integer sqrt | supported |
| `min` | yes | yes | `min` `(i32,i32)->i32` | present | present | present | integer min | supported |
| `max` | yes | yes | `max` `(i32,i32)->i32` | present | present | present | integer max | supported |
| `rand` | yes | yes | `rand` `(i32)->i32` | present | present (no `rand` capability gate observed) | present | `Math.random()` based; nondeterministic | supported but unsafe-for-strict-deterministic (future opt-in only) |
| `time` | yes | yes | `time` `()->i32` | present | present (no clock capability gate observed) | present | `Date.now()` truncated to i32; nondeterministic | supported but unsafe-for-strict-deterministic (future opt-in only) |
| `sleep` | yes | yes | `sleep` `(i32)->()` | present | present | present | no-op/warn/no-block in observed runtimes | legacy-compatible stub/no-op |
| `hash` | yes | yes | `hash` `(i32)->i32` | present | present | present | SHA-256 hex; name ambiguous | supported (SHA-256) |
| `keccak` | yes | yes | `keccak` `(i32)->i32` | present | present | present | SHA-256 approximation labeled/treated as keccak in code; **not Ethereum Keccak-256** | approximate / unsafe-for-blockchain-crypto |
| `sha256` | yes | yes | `sha256` `(i32)->i32` | present | present | present | SHA-256 hex | supported |
| `ai.generate` | yes | yes | `ai.generate` `(i32)->i32` (`ai_generate`) | present | present; live provider path uses `net.http` capability check per call | present stub (`""`) | open/secure use provider; mock/live mode dependent; contract runner returns empty string stub | supported (app profiles, mode-dependent) / stub in contract runner |
| `ai.embed` | yes | yes | `ai.embed` `(i32)->i32` (`ai_embed`) | present | present; live provider path uses `net.http` per call | present stub (`[]`) | app runtimes provider-backed; contract runner stub | supported (app profiles, mode-dependent) / stub in contract runner |
| `ai.classify` | yes | yes | `ai.classify` `(i32)->i32` (`ai_classify`) | present | present; live provider path uses `net.http` per call | present stub (`unknown`) | app runtimes provider-backed; contract runner stub | supported (app profiles, mode-dependent) / stub in contract runner |
| `fs.read` | yes | yes | `fs.read` `(i32)->i32` (`fs_read`) | not present | present (`fs.read` capability) | not present | secure runtime path checks capability and bounds | supported in secure-app only |
| `fs.write` | yes | yes | `fs.write` `(i32,i32)->i32` (`fs_write`) | not present | present (`fs.write` capability) | not present | side effect | supported in secure-app only |
| `fs.delete` | yes | yes | `fs.delete` `(i32)->i32` (`fs_delete`) | not present | present (`fs.delete` capability) | not present | side effect | supported in secure-app only |
| `web3.wallet` | yes | yes | `web3.wallet` `()->i32` (`web3_wallet`) | present | present (`web3` cap for local path; live also net-gated by provider) | not present (different stub names exist) | app runtimes use web3 provider | supported (app profiles, mode-dependent) |
| `web3.sign` | yes | yes | `web3.sign` `(i32)->i32` (`web3_sign`) | present | present (`web3` cap; live net-gated) | not present | local mock / live provider behavior differs | legacy-compatible (mode-dependent) |
| `web3.verify` | yes | **no (compile-time rejected)** | `web3.verify` `(i32,i32)->i32` (`web3_verify`) case exists | import exists; compares SHA-256(message) to signature string | import exists; returns `1` after checks | not present | compiler rejects source calls (`uncallable_builtin`); runtime stubs inconsistent; not real ecrecover | uncallable / inconsistent / unsafe legacy |
| `web3.keccak` | yes | yes | `web3.keccak` `(i32)->i32` (`web3_keccak`) | present | present (`web3` cap) | not present | local fallback SHA3-256 labeled approximate; live uses `web3_sha3` RPC | approximate/mode-dependent |
| `web3.balance` | yes | yes | `web3.balance` `(i32)->i32` (`web3_balance`) | present | present (`web3` cap) | not present (different stub name `web3_get_balance`) | value truncated to i32 in provider/runtime path | supported with data-loss warning |
| `web3.send` | yes | yes | `web3.send` `(i32)->i32` (`web3_send`) | present | present (`web3` cap) | not present | mock/local or RPC-dependent | supported (mode-dependent) |
| `require` | yes | registry callable (no special uncallable) | **no matching case found in inspected `generate_import`** | no matching env key | no matching env key | no matching env key | Accepted call forms (typechecker/lowering behavior): 1 or 2 args (`condition[, message]`). No direct WASM import; lowered to control flow + panic. Metadata primary signature does not represent the 1-arg form. | unresolved / not observed as runtime import |
| `assert` | yes | registry callable | **no matching case found in inspected `generate_import`** | no matching env key | no matching env key | no matching env key | Accepted call form (typechecker/lowering behavior): 1 arg (`condition`). No direct WASM import; lowered to control flow + panic. | unresolved / not observed as runtime import |
| `revert` | yes | registry callable | **no matching case found in inspected `generate_import`** | no matching env key | no matching env key | no matching env key | Accepted call forms (typechecker/lowering behavior): 0 or 1 arg (`[message]`). No direct WASM import; lowered to panic. Metadata primary signature does not represent the 0-arg form. | unresolved / not observed as runtime import |
| `emit` | yes | registry callable | `emit` `(i32)->()` | present (logs ptr/msg) | present (logs ptr) | present (gas charge + decode/log) | contract-hook-style import exposed in all inspected runtimes; behavior differs | experimental hook (runtime-exposed) |
| `storage_get` | yes | registry callable | `storage_get` `(i32)->i32` | present (global map) | present (global map) | present (JSON/state + gas) | exposed in all inspected runtimes; semantics differ | experimental hook (runtime-exposed) |
| `storage_set` | yes | registry callable | `storage_set` `(i32,i32)->()` | present | present | present | exposed in all inspected runtimes; semantics differ | experimental hook (runtime-exposed) |
| `storage_map_get` | yes | registry callable | `storage_map_get` `(i32,i32)->i32` | present | present | present | Args: explicit `mapId` (arg0, i32 handle) and `key` (arg1, i32 storage-key). Compiler Map ID (arg0) / Map key (arg1) restrictions (direct/module-call + indexed key checks): allowed `Int\|Bool\|Address`; rejected `U64\|U256\|Bytes32\|String\|Bytes`. Indexed Map ops use a compiler-generated map base handle (not an explicit source-level Map ID) but share key/value restrictions with direct storage_map_* builtins. Map reads return `Int` (MVP word slot). WASM ABI remains i32-based. Runtime logical parity established for supported i32-domain inputs only (host-hook conformance, Step 3.12); secure runtime internal key/mapId normalization differs from open/contract. | experimental hook (runtime-exposed, i32 key boundary) |
| `storage_map_set` | yes | registry callable | `storage_map_set` `(i32,i32,i32)->()` | present | present | present | Args: explicit `mapId` (arg0), `key` (arg1), `value` (arg2) — all i32 ABI slots. Map ID/key allowed: `Int\|Bool\|Address`; rejected: `U64\|U256\|Bytes32\|String\|Bytes`. Map value allowed: `Int\|U64\|U256\|Address\|Bytes32\|Bool`; rejected: `String\|Bytes`. Indexed Map ops use compiler-generated map base handle (not explicit source-level Map ID) but share key/value restrictions. WASM ABI remains i32-based. Runtime logical parity established for supported i32-domain inputs only (Step 3.12); secure runtime internal normalization differs from open/contract. | experimental hook (runtime-exposed, i32 key boundary) |
| `gas_left` | yes | registry callable | `gas_left` `()->i32` | present | present | present | exposed in all inspected runtimes; counter semantics differ | experimental hook (runtime-exposed) |
| `gas_charge` | yes | registry callable | `gas_charge` `(i32)->()` | present | present | present | exposed in all inspected runtimes; counter semantics differ | experimental hook (runtime-exposed) |
## 6. Additional observed host/runtime imports (not compiler-registry source builtins)
| WASM import | Sig | Provided by | Status | Note |
|---|---|---|---|---|
| `print` | `(i32)->()` (legacy numeric) | open app only | legacy-compatible | retained in `run.js` for old modules; secure runtime omits |
| `println` | `(i32)->()` (legacy numeric) | open app only | legacy-compatible | same as above |
| `string_eq` | `(i32,i32)->i32` | open app, secure app | supported internal ABI | emitted by codegen for string equality; not listed in `STDLIB_FUNCTIONS` |

## 7. Cryptographic correctness notes (normative text for docs)
- SHA-256, SHA3-256, and Ethereum Keccak-256 are different algorithms and are not interchangeable.
- `sha256`/`hash` are SHA-256 based (name `hash` is ambiguous but currently SHA-256).
- `keccak` is currently a SHA-256 approximation in all runtimes that implement it (`run.js`, `run_secure.js`, `run_contract.js`) and is **not** Ethereum Keccak-256.
- `web3.keccak` local fallback is SHA3-256 labeled approximate (not Ethereum Keccak-256). Live mode uses node `web3_sha3`.
- A genuine Ethereum Keccak-256 (`keccak256`) must be validated against known Ethereum test vectors before being exposed as real Keccak-256.

## 8. ABI v1 design target (non-implemented)
- Namespaced modules (`astrixa:*`) and explicit capability/determinism/profile metadata.
- Distinguish `string` (UTF-8 text) from `bytes` (arbitrary binary).
- Evaluate pointer-plus-length for v1; keep v0 unchanged in M1.
- Reserve `keccak256` for genuine Ethereum Keccak-256 only.
- No release-count/deprecation promise in M1.

## 9. M1 documentation rule
No M1 doc may claim an import/runtime behavior is "correct" merely because it exists in v0. Legacy baseline entries must carry status labels.
