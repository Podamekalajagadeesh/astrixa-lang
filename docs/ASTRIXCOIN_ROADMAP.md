# Astrixcoin Roadmap (ETH-like Chain)

Status: **not started**. This is a planning document for building an ETH-like blockchain ("Astrixcoin") with Astrixa. It does not describe implemented chain features.

## Baseline today
- Astrixa is alpha for AI-assisted approval workflows (compiler/WASM/runtime/CLI/LSP/playground).
- Primary validated workflow: `examples/ai_transaction_approval.ax` via `./scripts/validate_example.sh`.
- No blockchain node, consensus, mempool, tx/state engine, P2P, RPC, or contract deployment runtime exists in this repo.

## Gaps to close (minimum)
1. **Contract language**: `contract`/`state`/entrypoints/init semantics (RFC 0003 is aspirational).
2. **Types/values**: `U256`/fixed-width ints, `Address`, bytes/hash types, string-keyed state map.
3. **Chain context**: `msg.sender`/tx/block/env fields; deterministic contract builtin rules.
4. **Gas/execution**: gas model + metering in the real execution target; deterministic ABI/encoding.
5. **State/ledger**: accounts, storage layout, tx format/validation, receipts/events/logs, state transition.
6. **Node/network**: devnet node, RPC, mempool, block production/validation, consensus, P2P.
7. **Tooling**: compile/deploy/call flow, local devnet, test vectors/replay tests.

## Phased implementation (execution order)

### Phase A — Contract semantics (compiler)
- Write an implementation RFC superseding/aligning RFC 0003 with real syntax/semantics (**drafted: `rfcs/0013-astrixcoin-contract-subset.md`**).
- Add `Address` + `u256` (and required integer semantics) through lexer/parser/typechecker/codegen.
- Add `contract`/`state` declarations, storage field access, and deterministic restrictions.

### Phase B — Deterministic execution
- Define ABI/encoding for calls, storage keys/values, and events.
- Add gas accounting/limits and deterministic host/builtin behavior for contract execution.
- Implement state-map/storage runtime semantics.

### Phase C — Ledger/state transition
- Define tx/account/block/receipt formats and validation rules.
- Implement state transition (apply tx -> new state + receipt/logs), genesis config, replay tests.

### Phase D — Astrixcoin devnet/node
- Single-node devnet with RPC (submit tx, query state/balance/call).
- Mempool + block production/validation; then consensus and P2P.

## First concrete milestones
- [~] RFC 0013 draft implemented as compiler MVP subset (`contract/state/event`, `Address/u256/u64/bytes32/bytes/map`, `msg/tx/block` context, `require/revert/emit`, storage/map hooks, `gas_left`, ABI JSON). Not accepted/final.
- [x] Compiler can compile a minimal counter/transfer-style contract artifact (MVP; not chain-deployable).
- [~] Local MVP contract runner executes contract methods with JSON state/context and hook gas accounting (`runtime/run_contract.js`); no signed txs/state transition engine/receipts.
- [ ] Local state transition executes signed txs with gas + receipts.
- [ ] Single-node Astrixcoin devnet runs and serves RPC.
