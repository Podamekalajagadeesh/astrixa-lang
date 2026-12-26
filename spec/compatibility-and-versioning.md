# Compatibility and Versioning (M1 Baseline)

This document defines compatibility rules for ABI v0 (legacy baseline) and planning constraints for ABI v1. It does not authorize behavior changes in M1.

## 1. ABI v0 policy (legacy baseline)
- ABI v0 is a **documented legacy baseline**, not a correctness guarantee.
- M1 records observed behavior and labels it (`supported`, `legacy-compatible`, `unsupported`, `inconsistent`, `approximate`, `unsafe-for-deterministic/crypto`, `experimental`).
- M1 must not rename/remove ABI imports or change runtime semantics to "clean up" v0.
- Existing behavior remains unchanged unless a separate approved fix RFC is accepted.

## 2. Compatibility classes
- **Source-level compatibility:** ASTRIXA source that compiles under documented v0 behavior should continue to compile unless a separately approved language RFC changes it.
- **WASM import ABI compatibility:** Existing `env.*` import names/signatures used by emitted modules remain supported as legacy baseline during migration planning.
- **Runtime surface compatibility:** Runtimes may differ by profile (open app / secure app / experimental contract runner). Differences must be documented as profile exclusions, not hidden.
- **Behavioral compatibility:** Where v0 behavior is inconsistent/approximate/unsafe, docs must warn explicitly; compatibility does not imply correctness.

## 3. Deprecation rules (future, policy)
No fixed deprecation window or release-count promise is made in M1.

Before deprecating/removing/renaming any v0 ABI surface, all of the following are required:
1. Canonical ABI metadata parity tests are green (registry/codegen/runtime/spec).
2. Migration documentation exists (old -> new mapping, rationale, risk).
3. Compatibility alias/adapter strategy is defined and tested.
4. Explicit release approval is recorded.
5. Conformance fixtures cover both legacy and target paths during migration window.

## 4. ABI v1 planning constraints (future design target)
ABI v1 may introduce:
- namespaced imports (`astrixa:*`),
- explicit capability/determinism/profile metadata,
- distinct `string` (UTF-8 text) and `bytes` (arbitrary binary),
- pointer-plus-length representations for binary/text buffers,
- corrected cryptographic primitive naming (`keccak256` reserved for genuine Ethereum Keccak-256 with known test vectors).

ABI v1 must not:
- present approximations as real cryptographic primitives,
- silently change v0 semantics without migration path,
- claim deterministic blockchain-crypto guarantees without test vectors and profile rules.

## 5. Runtime/profile compatibility matrix (M1)
- **App (open, `run.js`)**: legacy/permissive baseline.
- **Secure app (`run_secure.js`)**: deny-by-default capability-gated baseline; profile-specific exclusions (e.g. no legacy numeric `print/println` aliases). `input` import exists but is `io.input`-gated and stubbed.
- **Experimental contract runner (`run_contract.js`)**: contract-hook MVP baseline; not app-runtime compatible and not production VM.

Identical outputs are required only for fixtures explicitly assigned to the same profile.

## 6. Change control (M1-related)
Allowed after M1 implementation approval (not in M1-A): docs reconciliation, behavior-preserving metadata refactoring, tests/parity checks, conformance scripts, CI additions, minimal compiler frontend API for shared parsing/diagnostics.

Prohibited in M1: language-semantic changes, runtime behavior changes, ABI renames/removals, contract promotion, chain/coin implementation.

## 7. Outstanding decisions (not silently resolved)
- Canonical metadata field set for `StdlibFunction` extension vs same-module canonical table.
- ABI v1 pointer-plus-length adoption details.
- `string` vs `bytes` acceptance rules per builtin in v1.
- Post-M1 handling of runtime `web3.verify` stubs (unreachable/legacy) vs compile-time rejection only.
- Future strict deterministic profile trigger (flag/env/profile name), while default secure-app behavior remains unchanged.
- Contract hook versioning location (`host-abi` section vs separate contract ABI spec) while preserving one canonical metadata source.
