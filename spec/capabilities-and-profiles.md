# Capabilities and Execution Profiles (M1 Baseline)

This document defines the M1 capability/profile vocabulary based on observed repository behavior. It does **not** introduce new enforcement.

## 1. Profiles

### 1.1 App (open) profile
- **Runtime:** `runtime/run.js`
- **Purpose:** local/dev/open execution of compiled ASTRIXA wasm modules.
- **Policy:** permissive legacy host surface; no capability gating framework.
- **Observed behavior (env-key inventory):** 38 env keys. Includes core/math/time/crypto/AI/Web3 imports, legacy numeric `print/println`, and internal `string_eq`. Also exposes contract-hook-style imports (`emit`, `storage_get/set/map_get/map_set`, `gas_left/gas_charge`) with simple in-memory/global-counter behavior. Does not expose `fs_*` imports. `require/assert/revert` were not observed as runtime env keys.
- **Determinism:** not guaranteed (`time`, `rand`, live AI/Web3/network-dependent behavior when configured).

### 1.2 Secure app profile
- **Runtime:** `runtime/run_secure.js`
- **Purpose:** capability-gated app execution.
- **Policy:** deny-by-default. Default capability set contains `io.print` only.
- **Observed behavior (env-key inventory):** 39 env keys. Includes core/math/time/crypto/AI/Web3 imports, `fs_read/write/delete`, `input` (import exists), internal `string_eq`, and contract-hook-style imports (`emit`, `storage_get/set/map_get/map_set`, `gas_left/gas_charge`) with simple in-memory/global-counter behavior. Does not expose legacy numeric `print/println`. `require/assert/revert` were not observed as runtime env keys.
- **Determinism:** **not guaranteed**. Capability gating is not determinism. `rand` and `time` are currently ungated by observed handlers; live AI/Web3 calls are gated by `net.http` capability checks in provider paths when configured; `input` is capability-gated (`io.input`) but stubbed.

### 1.3 Experimental contract-deterministic profile (MVP runner)
- **Runtime:** `runtime/run_contract.js`
- **Purpose:** execute RFC 0013 contract MVP methods locally with JSON state/context.
- **Policy:** no secure-app capability framework; fixed env object for local contract execution.
- **Observed behavior (env-key inventory):** 35 env keys. Includes `panic/hash/sha256/keccak` (keccak is SHA-256 approximation in code), contract hooks (`emit`, `storage_get/set/map_get/map_set`, `gas_left/gas_charge`), selected core/math/time helpers (`sleep` no-op, `input` returns 0, `exit` exits process), and stubbed AI/web3 helper names (`ai_*`, `web3_get_balance/transfer/call/gas_price`) used by this runner. No `fs_*`; no `require/assert/revert` observed.
- **Status:** **experimental only; not a production blockchain VM**. No ledger, consensus, validator network, P2P, tx mempool/validation engine, or native coin implementation.

## 2. Capability names (observed/declared)

Declared in `runtime/run_secure.js`:
- `io.print` (default)
- `io.input` (declared capability, but runtime has no `input` host import)
- `fs.read`, `fs.write`, `fs.delete`, `fs.stat` (`fs.stat` declared, not exposed as host import)
- `net.connect`, `net.listen`, `net.http` (`connect/listen` declared, no host imports)
- `process.exit`, `process.exec` (`exec` declared, no host import)
- `crypto.sign`, `crypto.verify` (declared, no host imports)
- `web3` (legacy coarse gate for local web3 path)
- `mem.unsafe` (declared, no host import)

Observed env grants (`run_secure.js`): `ASTRIXA_ALLOW_FS_READ/WRITE/DELETE`, `ASTRIXA_ALLOW_PROCESS_EXIT`, `ASTRIXA_ALLOW_WEB3`, `ASTRIXA_ALLOW_NETWORK`, and raw `ASTRIXA_CAPABILITIES`.

## 3. Builtin/capability matrix (M1 observed)

| Surface | App (open) | Secure app | Experimental contract runner | Notes |
|---|---|---|---|---|
| `print/println` (text/int split imports) | available (`print_text/int`, `println_text/int`, legacy `print/println`) | available (`print_text/int`, `println_text/int`, `io.print` required) | available (`print_text/int`, `println_text/int`) | legacy numeric `print/println` present in open runtime only |
| `input` | present but stubbed (warn/returns 0) | present but capability-gated (`io.input`) then stubbed returns 0 | present but stubbed (returns 0) | default secure caps do not include `io.input` |
| `len`, math, `string_eq` | available | available | available for observed names in env (`len`, math, `string_eq`) | `string_eq` is internal codegen import, not registry builtin |
| `panic` | available | available (ungated) | available | fatal/trap behavior differs by runtime (exit/throw) |
| `exit` | available | requires `process.exit` | available (calls process.exit) | host termination |
| `rand` | available | available (no rand gate observed) | available | nondeterministic |
| `time` | available | available (no clock gate observed) | available | nondeterministic |
| `sleep` | available no-op/warn | available no-op | available no-op | no blocking sleep |
| `hash/sha256/keccak` | available | available | available | `keccak` is SHA-256 approximation in inspected runtimes; not Ethereum Keccak-256 |
| `ai.generate/embed/classify` | available (provider) | available; live calls require `net.http` per request | stubbed (`""`/`[]`/`unknown`) | contract runner is not provider-backed for these names |
| `fs.read/write/delete` | unavailable | available with `fs.read/write/delete` caps | unavailable | secure runtime validates capability/bounds/path handling |
| `web3.wallet/sign/keccak/balance/send` | available (provider) | available; local `web3` cap + live `net.http` gate by provider path | not present under these names (contract runner exposes different web3 stub names) | mode-dependent; `balance` truncates to i32 |
| `web3.verify` | import exists but source call is compile-time rejected; runtime compares SHA-256(message) to signature | import exists but source call is compile-time rejected; runtime returns `1` after checks | not present | inconsistent/unsafe legacy stub behavior; no real ecrecover |
| `require/assert/revert` | not observed as env imports | not observed as env imports | not observed as env imports | Source builtins exist but no direct env import; lowered to control flow/panic. Accepted call forms: `require` 1 or 2 args, `assert` 1 arg, `revert` 0 or 1 arg. Metadata primary signatures do not represent all accepted forms. |
| `emit/storage_*/gas_*` | present (simple global hooks) | present (simple global hooks) | present (stateful JSON/gas/event behavior) | exposed in all inspected runtimes but semantics differ; not production contract support |

## 4. Determinism classification (M1-C Phase 5, evidence-based/observational)
- **Deterministic-within-runtime (same runtime/engine/input/state; not cross-platform proof):** pure math/control-flow and `abs/pow/sqrt/min/max` (observed repeatable; JS `|0` truncation semantics apply), `len`/`string_eq` on valid inputs.
- **Deterministic algorithm (observed, SHA-256 only):** `hash`/`sha256` match SHA-256 known vector (`sha256("abc")=ba7816...`) in tested runtime paths.
- **Approximate / cryptographically unsafe identity:** `keccak` in runtimes is SHA-256 approximation (observed same as SHA-256 for "abc", logged as approximation). `web3.keccak` local mode returns SHA3-256 (`0x3a985d...`) and is explicitly approximate, **not** Ethereum Keccak-256 (`0x4e0365...`). Never treat SHA-256/SHA3-256/Ethereum Keccak-256 as interchangeable.
- **Time/random nondeterministic:** `time` is wall-clock dependent (`Date.now()|0`, wrap/low-32-bit behavior); `sleep` is no-op/warning (not a deterministic scheduler). `rand` is nondeterministic (`Math.random()`), no seed/control API exposed.
- **Provider/network/config dependent:** AI (`ai_generate/classify/embed`) mock mode can be deterministic for fixed config, but live mode is network/provider/model dependent and not guaranteed reproducible. Web3 live calls are network/node dependent; local web3 mocks are config-dependent; `web3.verify` is local SHA-256 comparison (not signature recovery) and unsafe as signature proof.
- **Filesystem/environment dependent:** `fs_read/fs_write/fs_delete` depend on host filesystem state/permissions/path.
- **Contract runner:** experimental local runner; JSON-serialized state/receipt behavior may be repeatable within the same runner model, but this is not production blockchain determinism.
- **Unsupported/stubbed:** `input`.

Evidence/limits are recorded in `spec/abi-conformance.v0.json` (`determinism_observations`) and `runtime/tests/determinism_conformance.test.mjs`. Capability enforcement does **not** imply determinism.

## 5. Future strict deterministic profile (planned only, not M1)
A future opt-in strict deterministic profile may gate/forbid `rand/time`, live network/AI/Web3, filesystem/process effects, and non-deterministic host environment access. **M1 does not add these restrictions.** Existing secure-app behavior remains unchanged.

## 6. Security and audit notes
- `run_secure.js` is capability-gated but not a complete sandbox spec.
- `run.js` is intentionally open/dev-oriented.
- `run_contract.js` is an experimental local runner; not a consensus VM and not suitable as production chain execution evidence.
