# RFC 0014 — M1 Specification + ABI Baseline

- **Status:** Accepted planning baseline; approval-gated M1 implementation is underway
- **Date:** 2026-05-15
- **Scope:** Specs/docs/planning for ASTRIXA language, compiler, runtimes, stdlib, SDK/dev tools
- **Related:** `0002`, `0003`, `0006`, `0007`, `0008`, `0009`, `0010`, `0011`, `0013`, `docs/ASTRIXCOIN_ROADMAP.md`

## 1. Summary
RFC 0014 defines the M1 baseline for documenting and validating current ASTRIXA behavior: core language v0, host ABI v0 (legacy baseline), capabilities/profiles, and conformance planning. It exists to remove spec/runtime drift before further language or blockchain-development expansion.

This RFC preserves ASTRIXA’s Rust compiler + WASM architecture, AI-assisted workflow identity, and the repository boundary separating the language from future Astrix Chain/Coin implementations.

## 2. Decision
Adopt M1 as a **specification + ABI baseline** phase. M1 records observed behavior, labels legacy/inconsistent/approximate/unsupported/experimental surfaces, and defines parity/conformance work to be executed only after M1 implementation approval.

## 3. Approved decisions
1. **ABI metadata source of truth:** Extend `StdlibFunction` in `compiler/src/stdlib.rs` with canonical ABI metadata. If this causes excessive structural churn, use one canonical metadata table in the same module, but enforce complete registry parity through tests. Never maintain two independent sources of truth.
2. **`web3.verify`:** Keep compile-time rejection until genuine cryptographic signature verification is implemented (real ecrecover/verification primitive with defined semantics). Do not introduce a misleading compatibility verification builtin.
3. **Keccak:** Preserve current behavior during M1, but document existing implementations as incompatible approximations. Reserve `keccak256` for a genuine Ethereum Keccak-256 implementation validated against known Ethereum test vectors.
4. **Deterministic execution:** Plan a future opt-in strict deterministic profile. Do not change existing secure-app behavior or introduce `rand/time` restrictions during M1.
5. **String/bytes ABI:** Distinguish UTF-8 strings from arbitrary binary bytes in future ABI design. Document current ABI v0 behavior separately. Evaluate pointer-plus-length representation for ABI v1. Do not declare the current string ABI normative prematurely.
6. **LSP:** Permit a minimal public compiler frontend API for shared parsing/diagnostics. Do not create a new crate unless a concrete technical blocker requires it.
7. **Contract testing:** Include experimental contract-runner fixtures in a separate contract test suite. Do not combine them with app-runtime conformance or imply production VM support.

## 4. M1 implementation boundary (normative)

### Prohibited in M1
- language-semantic changes
- runtime behavior changes
- ABI renames/removals
- contract promotion
- chain/coin implementation (no node, ledger, consensus engine, validator network, P2P network, or native coin)

### Permitted only after M1 implementation approval
- documentation/spec additions and reconciliation
- ABI metadata refactoring in compiler (behavior/output-preserving)
- tests and parity checks
- conformance scripts/fixtures
- CI additions
- minimal public compiler frontend API changes for shared parsing/diagnostics

This RFC authoring step is planning/spec only. No M1 implementation begins before approval.

## 5. Repository boundary
This repository contains the ASTRIXA language, compiler, runtimes, standard libraries, SDKs, developer tools, and specifications. It does **not** implement an Astrix blockchain node, ledger, consensus engine, validator network, P2P network, or native coin. Chain-development libraries/specs may be developed here; Astrix Chain/Coin are separate projects.

## 6. ABI v0 (legacy baseline) and v1 (future target)

### ABI v0
ABI v0 is a **documented legacy baseline**, not a correctness guarantee. Every v0 surface must be labeled:
`supported`, `legacy-compatible`, `unsupported`, `inconsistent`, `approximate`, `unsafe-for-deterministic/crypto`, or `experimental`.

Known legacy facts that must remain explicitly documented:
- `web3.verify` is compile-time rejected; runtime host stubs exist and are inconsistent (`run.js` SHA-256 compare, `run_secure.js` returns `1`). No misleading compatibility builtin.
- `keccak` is currently a SHA-256 approximation in runtimes implementing it (not Ethereum Keccak-256).
- local `web3.keccak` fallback is SHA3-256 labeled approximate (not Ethereum Keccak-256); live behavior depends on RPC `web3_sha3`.
- `rand`/`time` are nondeterministic and currently ungated in secure app runtime.
- `input` is stubbed (open/contract return 0; secure requires `io.input` then returns 0; default secure caps deny).
- contract-hook-style imports `emit/storage_*/gas_*` are exposed in all inspected runtimes (`run.js`, `run_secure.js`, `run_contract.js`) with different semantics; this is experimental hook exposure, not production contract support.
- `require/assert/revert` are registry entries but were not observed as codegen import cases or runtime env imports in inspected files (unresolved/needs follow-up verification).

### ABI v1 (frozen design; partial implementation)
ABI v1 defines namespaced imports (`astrixa:*`), explicit capability/determinism/profile metadata, `string`/`bytes` distinction, and pointer-plus-length evaluation. The compiler emits the approved ABI v1 marker for binary output, and open/secure runtimes validate marker identity before rejecting ABI v1 execution as unsupported. The contract runner remains ABI v0-only; ABI v1 runtime execution and v1 host imports are not implemented. `keccak256` is reserved for genuine Ethereum Keccak-256 validated by known test vectors.

No fixed deprecation/release-count promise is made. Deprecation/removal/rename requires parity tests, migration docs/tooling, alias/adapter plan, and explicit release approval.

## 7. String/memory ABI
The current string/memory ABI is **non-normative** in M1. Verified current behavior and unresolved questions are recorded in `spec/string-memory-abi-draft.md`. M1 does not declare pointer/lifetime/ownership/encoding/growth guarantees normative.

## 8. Cryptographic correctness
- SHA-256, SHA3-256, and Ethereum Keccak-256 are different algorithms and not interchangeable.
- Existing `keccak` / local `web3.keccak` approximations must not be presented as genuine Ethereum Keccak-256 or real blockchain cryptography.
- Genuine `keccak256` requires known Ethereum test vectors before acceptance/exposure.

## 9. Profiles
M1 defines three profiles:
- **App (open)** — `runtime/run.js`, permissive legacy baseline.
- **Secure app** — `runtime/run_secure.js`, deny-by-default capability-gated baseline.
- **Experimental contract-deterministic** — `runtime/run_contract.js`, RFC 0013 MVP local runner only; not a production blockchain VM.

Conformance must not force identical behavior across profiles; profile exclusions are documented.

## 10. Count validation
All builtin/import counts are provisional until automated checks derive them from compiler registry, codegen import map, runtime import maps, and spec tables. M1 reports category-specific counts only.

Verified by source inspection in this audit (method in `spec/host-abi-v0.md`): 39 compiler registry entries; 38 callable source builtins; 1 uncallable (`web3.verify`); 39 inspected codegen import-map cases/unique names; 38 `run.js` env keys; 39 `run_secure.js` env keys; 35 `run_contract.js` env keys.

Runtime env-key counts are not proof of complete generated-import compatibility or end-to-end reachability. `string_eq` is an internal codegen import (not a registry builtin). `print`/`println` source builtins map to multiple generated import names (`*_text`/`*_int`).

## 11. M1 implementation plan (post-approval)

### M1-A (this phase, docs/spec only)
Create/finalize: `spec/README.md`, `spec/host-abi-v0.md`, `spec/core-language-v0.md`, `spec/capabilities-and-profiles.md`, `spec/compatibility-and-versioning.md`, `spec/string-memory-abi-draft.md`, `rfcs/0014-m1-spec-abi-baseline.md`; reconcile `docs/STATUS_REFERENCE.md`, `docs/WASM_RUNTIME.md`, `docs/PROJECT_STRUCTURE.md`, `docs/AI_PRIMITIVES.md`, and `README.md` only where necessary.

### M1-B (approved later, behavior-preserving)
Canonical ABI metadata in `compiler/src/stdlib.rs`; output-identical codegen consumption; minimal compiler frontend API for parse/diagnostics (no new crate unless blocked); LSP uses it; parity tests for registry/codegen/runtime/spec.

### M1-C (approved later)
Conformance fixtures/scripts and CI additions. Separate suites: `app`, `secure-app`, `experimental-contract`. Default CI deterministic/local only (no live network/AI). Keep `scripts/validate_example.sh` unchanged.

## 12. Acceptance criteria
1. M1 specs/RFC exist and label ABI v0 as legacy baseline; ABI v1 as future target; string/memory ABI as non-normative.
2. M1 boundary is explicit (no semantics/runtime behavior/ABI rename-removal/contract promotion/chain-coin implementation).
3. Counts are category-specific and marked provisional pending automated derivation.
4. Crypto distinctions (SHA-256/SHA3-256/Ethereum Keccak-256) and keccak approximation warnings are explicit.
5. `web3.verify` remains compile-time rejected and no misleading compat builtin is proposed.
6. `rand/time` unchanged in M1; strict deterministic profile is future opt-in only.
7. App/secure-app/experimental-contract suites are separated with documented exclusions.
8. Minimal compiler frontend API is allowed for M1-B; no new crate unless concrete blocker is approved.
9. Primary AI workflow remains unchanged.

## 13. Unresolved technical questions (explicit)
1. Canonical metadata field set for `StdlibFunction` extension (minimum fields listed in planning notes).
2. ABI v1 pointer-plus-length shape for `string`/`bytes` and migration model.
3. Per-builtin `string` vs `bytes` acceptance rules in v1.
4. Post-M1 handling of runtime `web3.verify` host stubs (document-only now).
5. Future strict deterministic profile trigger (flag/env/profile name).
6. Contract hook versioning location (host-abi section vs separate contract-abi spec) while keeping one canonical metadata source.
