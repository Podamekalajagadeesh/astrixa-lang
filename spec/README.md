# ASTRIXA Specifications (M1 Baseline)

This directory contains the **M1 specification baseline** for the ASTRIXA language and runtime interfaces, based on observed repository behavior (RFC 0014).

## Status and intent
- These documents are **specification/docs artifacts** created for M1 planning baseline.
- They describe **current observed behavior** and clearly label legacy/inconsistent/approximate/unsupported/experimental areas.
- They do **not** change compiler/runtime behavior.
- ABI v0 is a **documented legacy baseline**, not a correctness guarantee.
- ABI v1 is a frozen design contract with partial compiler/validation implementation; runtime execution remains unsupported.
- The string/memory ABI draft is **non-normative**.

## Normative scope for M1
M1 specs are normative only for:
- documenting current language/runtime/ABI behavior as observed,
- defining profile/capability vocabulary,
- defining compatibility/versioning rules,
- defining conformance/planning boundaries.

M1 specs are **not** normative for:
- unresolved string/memory ownership/lifetime/encoding edge cases,
- future ABI v1 layout decisions,
- contract production semantics,
- blockchain node/ledger/consensus/network/coin behavior.

## Documents
- [`core-language-v0.md`](./core-language-v0.md) — observed core language syntax/semantics and current limits.
- [`host-abi-v0.md`](./host-abi-v0.md) — legacy host ABI v0 inventory, status labels, and profile/runtime support.
- [`capabilities-and-profiles.md`](./capabilities-and-profiles.md) — app, secure-app, and experimental contract-deterministic profiles.
- [`compatibility-and-versioning.md`](./compatibility-and-versioning.md) — v0 baseline rules, v1 migration constraints, deprecation policy.
- [`string-memory-abi-draft.md`](./string-memory-abi-draft.md) — verified current string/memory behavior + unresolved questions (non-normative).
- [`host-abi-v1-design.md`](./host-abi-v1-design.md) — **FROZEN DESIGN BASELINE — PARTIALLY IMPLEMENTED — NOT A RELEASE GUARANTEE.** The compiler emits the approved ABI v1 marker and runtimes validate marker identity, but current runtimes reject ABI v1 artifacts before instantiation; ABI v0 remains the supported runtime baseline.

## ABI v1 runtime-contract freeze (Step 4.6-E, frozen contract)
- [`abi-conformance.v1.json`](./abi-conformance.v1.json) — canonical ABI v1 feature registry / runtime-contract freeze record and current implementation observations.
- [`abi-conformance.v1.draft.json`](./abi-conformance.v1.draft.json) — earlier scaffolding draft; superseded by `abi-conformance.v1.json` for runtime-contract/feature-registry freeze.
- Initial U64 marker profile (`u64_i64_slice_v1_minimal`, design-approved and compiler-emitted): required `[1,6]`, optional `[]`; runtimes validate its marker but reject execution; Feature 8 is conditional only when `astrixa:v1` imports are present; Feature 7 is not claimable as supported until InvalidConversion runtime transport is specified/implemented.
- InvalidConversion runtime transport: **UNRESOLVED**. Non-constant checked U64 conversions remain unavailable. Constant-fold-only conversions remain supported as currently implemented.

## ABI conformance manifest (M1-C Phase 1)
- [`abi-conformance.v0.json`](./abi-conformance.v0.json) — observational, machine-readable runtime/profile import observations and known compatibility exceptions.
- **Canonical source of truth remains** `compiler/src/stdlib.rs` (source builtins + compiler ABI metadata) and `compiler/src/codegen/wasm.rs` (import rendering). The manifest must not duplicate/redefine the 43 source builtin declarations.
- The manifest records observations (presence/signature/profile/status/capability notes) and explicit exceptions. **Import presence does not prove implementation correctness or security enforcement.**
- Validation test: `cd compiler && cargo test --test abi_conformance_manifest --quiet`
- When runtime behavior/import surfaces change intentionally, update the manifest observations and keep exceptions explicit (do not silently “fix” by changing semantics in Phase 1).

## Repository boundary
This repository covers the ASTRIXA language, compiler, runtimes, stdlib, SDKs/dev tools, and specs. It does **not** implement an ASTRIXA blockchain node, ledger, consensus engine, validator network, P2P network, or native coin. Chain-development libraries/specs may exist here; chain/coin implementations are separate projects.

## Evidence sources (primary)
- Compiler registry/import mapping: `compiler/src/stdlib.rs`, `compiler/src/codegen/wasm.rs`
- Runtime hosts: `runtime/run.js`, `runtime/run_secure.js`, `runtime/run_contract.js`, `runtime/ai_provider.js`, `runtime/web3_provider.js`
- Compiler/frontend pipeline: `compiler/src/pipeline.rs`, `compiler/src/web.rs`
- LSP: `lsp/src/*`, `lsp/Cargo.toml`
- Playground: `playground/index.html`, `playground/static/astrixa_compiler.js`
- Existing status docs/RFCs: `docs/STATUS_REFERENCE.md`, `docs/WASM_RUNTIME.md`, `docs/AI_PRIMITIVES.md`, `docs/PROJECT_STRUCTURE.md`, `rfcs/*`
