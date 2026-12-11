# Examples that do not compile yet

These five are here, and not in `examples/`, because a visitor who opens
`examples/` and finds a third of the files fail on the first line has learned
less about the language than one who finds six that work.

They are not abandoned. Each wants a specific piece of the language, and
`KNOWN_UNCOMPILABLE_EXAMPLES` in `compiler/tests/wat_validity.rs` names what
that is for each file. That test scans this directory too, so:

- if one of these starts compiling, the test **fails** and tells you to move it
  back up and delete its allowlist entry;
- if one of these breaks differently, the allowlist reason is stale and should be
  re-derived rather than left to drift.

A file belongs in `examples/` when it compiles and its output is asserted, not
when someone intends to get to it.

## What each one is waiting on

| File | Waiting on |
| --- | --- |
| `contract_with_ai_advanced.ax` | Objects and field access — `msg.sender`, and a `state` map keyed by string. `a.b` is module access, so there is no field syntax. |
| `wallet_contract.ax` | The same: `msg.sender`. |
| `package_usage_example.ax` | Calls `factorial`, which no module defines, and `print`s with several arguments at once. |
| `smart_contract_token.ax` | A `u256` type. There is no 32- or 64-bit integer in the language yet. |
| `defi_portfolio_demo.ax` | `import "ai-tools"`, which no module provides. |

Planned direction (not implemented): [docs/ASTRIXCOIN_ROADMAP.md](../../docs/ASTRIXCOIN_ROADMAP.md) and [rfcs/0013-astrixcoin-contract-subset.md](../../rfcs/0013-astrixcoin-contract-subset.md).
