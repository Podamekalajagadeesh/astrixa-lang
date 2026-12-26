# ASTRIXA WASM Runtime (M1 Baseline)

This document describes the **current observed** WASM execution path in this repository. For the normative M1 baseline index, see [`../spec/README.md`](../spec/README.md).

## Current execution model (observed)
- The compiler emits **WebAssembly text (WAT)** via the Rust pipeline (`compiler/src/pipeline.rs`).
- Runtimes execute **WASM binary**. Tooling (e.g. `wat2wasm`) converts `.wat` to `.wasm`; no `.wasm` binaries are committed as source artifacts.
- Host APIs are provided by Node runtimes and (for compilation) browser playground tooling.

## Supported runtime paths

| Path | Purpose | Status |
|---|---|---|
| `runtime/run.js` | Open app runtime (dev-oriented) | Supported legacy baseline |
| `runtime/run_secure.js` | Secure app runtime with capability checks | Supported legacy baseline |
| `runtime/run_contract.js` | Experimental RFC 0013 contract MVP runner (JSON state/context) | Experimental, not production blockchain VM |
| `playground/` | Browser compiler/playground (compile/inspect/run in-page) | Working for supported examples; browser host ABI is limited to playground-provided imports |

## Quick start (actual current flow)

```bash
# Build compiler
cargo build --manifest-path compiler/Cargo.toml --release

# Compile source to WAT
./compiler/target/release/astrixa examples/ai_transaction_approval.ax

# Assemble and run (manual)
npx wat2wasm examples/ai_transaction_approval.wat -o /tmp/approval.wasm
node runtime/run.js /tmp/approval.wasm

# Or use repo scripts
./scripts/run_primary_example.sh
./scripts/validate_example.sh
```

## Host ABI baseline
- ABI v0 is a **documented legacy baseline**, not a correctness guarantee.
- Import module is currently `env`.
- String values are currently passed as `i32` pointers to NUL-terminated bytes in linear memory (non-normative draft details in `spec/string-memory-abi-draft.md`).
- See [`../spec/host-abi-v0.md`](../spec/host-abi-v0.md) for inventory, support labels, and profile differences.

## Profiles
- **App (open):** `runtime/run.js`
- **Secure app:** `runtime/run_secure.js` (deny-by-default; default `io.print`)
- **Experimental contract-deterministic:** `runtime/run_contract.js` (local contract MVP only)

See [`../spec/capabilities-and-profiles.md`](../spec/capabilities-and-profiles.md).

## Known limitations / non-goals (current)
- No stable normative string/memory ABI yet.
- No production blockchain VM/ledger/consensus/node in this repository.
- `keccak` in runtimes is an incompatible approximation (SHA-256) and not Ethereum Keccak-256; local `web3.keccak` fallback is SHA3-256 labeled approximate.
- `web3.verify` is compile-time rejected by compiler; runtime stub behavior is legacy/inconsistent and must not be treated as real signature verification.
- `rand` and `time` are nondeterministic and currently ungated in secure runtime (M1 documents only; no behavior change).

## Historical note
Older versions of this document described interpreter/VM/bytecode JS APIs (`run_astrixa*`, `compile_astrixa`, gas-metered VM). Those APIs are not the current compiler/runtime contract described by this M1 baseline.
