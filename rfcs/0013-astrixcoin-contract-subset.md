# RFC 0013: Astrixcoin Contract Subset (Draft)

- **Start Date:** 2026-12-10
- **Author:** Project
- **Status:** Draft
- **Tracking Issue:** TBD

## Summary

Define the first implementable contract subset for Astrixcoin (an ETH-like chain built with Astrixa). This RFC is a planning/spec draft only; no contract syntax or chain runtime is implemented.

## Motivation

Astrixa's current focus is validated AI-assisted approval workflows. The stated next product direction is Astrixcoin, but the repo lacks contract/state primitives and chain execution components. An implementation-oriented RFC is required before compiler/runtime work.

## Scope (v0 contract subset)

### Must be added to the language/compiler
- `contract` declarations and contract entrypoints.
- `state` declarations with explicit storage layout.
- Types: `Address`, `u256` (deterministic fixed-width integer semantics), bytes/hash primitives as needed.
- String-keyed state map (or explicit map type) with deterministic semantics.
- Ambient context reads: `msg.sender` (and minimal tx/block fields required by examples), read-only.

### Determinism/constraints
- No nondeterministic builtins in contract execution (`rand`, `time`, network/AI host calls) unless explicitly modeled as chain inputs/oracles.
- No filesystem/process/network capabilities in contract VM.
- Gas metering and execution limits required; out-of-gas is a deterministic failure.

### Out of scope (later RFCs)
- Full Solidity/EVM compatibility.
- Async/await in contracts.
- Rich standard library, generics, dynamic strings in storage beyond defined encoding.
- Consensus/P2P details beyond execution/state transition interfaces.

## Guide-level sketch (non-binding)

```astrixa
// illustrative only - not supported by current compiler
contract Counter {
  state value: u256

  fn inc() {
    value = value + 1
  }
}
```

## Implementation plan

1. Compiler: parse/typecheck/codegen for `contract`/`state`/`Address`/`u256`/`msg.sender` (behind explicit feature gate/tests).
2. Execution: deterministic ABI, storage encoding, gas accounting.
3. Ledger: tx/state transition/receipts, then devnet node/RPC.

## Open questions

- Exact integer overflow behavior (trap vs checked error vs modular) for `u256`.
- State map key/value encoding and gas schedule.
- Minimal `msg`/`tx`/`block` surface for v0.
- Whether contract execution targets WASM-with-gas or a dedicated VM first.

## Relationship to existing RFCs

- RFC 0003 describes intent but is aspirational and not implementable as written.
- This RFC should supersede/ground RFC 0003 once semantics and syntax are agreed.
