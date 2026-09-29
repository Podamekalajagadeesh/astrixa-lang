# ASTRIXA Runtime

Two Node.js runtimes that execute compiled Astrixa WebAssembly. This file
describes what they actually provide; for what the language itself supports, see
[docs/STATUS_REFERENCE.md](../docs/STATUS_REFERENCE.md).

---

## Quick start

```bash
# `astrixa` emits WebAssembly *text*. The runtime executes *binary*, so
# wat2wasm sits between them. There is no committed .wasm to run.
npx wat2wasm examples/ai_transaction_approval.wat -o /tmp/approval.wasm
node run.js /tmp/approval.wasm
```

Or let a script do both steps:

```bash
./scripts/run_primary_example.sh
```

### The two runtimes

| | Purpose |
|---|---|
| [`run.js`](run.js) — 623 lines | The open runtime. Every builtin is available. |
| [`run_secure.js`](run_secure.js) — 869 lines | Capability-gated. Nothing outside `io.print` is permitted unless you opt in with an environment variable. |
| [`ai_provider.js`](ai_provider.js) — 372 lines | The mock/live AI split, shared by both runtimes. |
| [`web3_provider.js`](web3_provider.js) | The local/live Web3 split, also shared by both runtimes. |
| [`test_support/stub_openai.js`](test_support/stub_openai.js) | An OpenAI-shaped HTTP stub, so the live path is testable without a key. |

They are not interchangeable. `run_secure.js` provides `fs.read`/`fs.write`/
`fs.delete` and `run.js` does not, so a program that uses `fs.read` instantiates
under one and fails to instantiate under the other. `run.js` also keeps the
legacy numeric `print`/`println` imports, which `run_secure.js` no longer
provides — only `runtime/test_simple.wat` still needs those.

---

## Two string conventions, and why they matter

Codegen represents a string literal as a `(ptr, len)` pair of two `i32`s, so it
is handed to the host as **two arguments**. A host function that returns text
writes into linear memory and returns **one pointer** to a NUL-terminated
buffer.

That is why there are three print functions per verb rather than one:

| Import | Signature | Use it for |
|---|---|---|
| `print_str` / `println_str` | `(i32 i32) -> void` | a string literal |
| `print_int` / `println_int` | `(i32) -> void` | an integer |
| `print_cstr` / `println_cstr` | `(i32) -> void` | a string the host returned, e.g. `ai.generate` |

Lowering picks between them from the argument's type. When it picks the wrong
one, the program prints a raw memory address rather than the text — the runtime
prints `2048`, not `hello`.

The memory is **exported by the module, not imported**. Every host in this
repository reads `instance.exports.memory` after instantiation; an earlier
version passed its own `WebAssembly.Memory` in as an import and every read
returned zeroes, so programs printed spaces.

`len` counts **bytes** to the NUL, not characters.

---

## What `run.js` provides

Thirty-three imports under `env`. The compiler's registry of builtins is
`STDLIB_FUNCTIONS` in `compiler/src/stdlib.rs` — 29 entries, which the two
runtimes implement between them.

**Core** — `print_str`, `println_str`, `print_int`, `println_int`, `print_cstr`,
`println_cstr`, `len`, `string_eq`, `panic`, `exit`, `input` (a stub that warns
and returns 0), plus legacy `print`/`println`

**Math** — `abs`, `pow`, `sqrt`, `min`, `max`, `rand`

**Time** — `time`, `sleep` (a no-op: a synchronous WASM import cannot block)

**Crypto** — `hash`, `sha256`, `keccak`

**AI** — `ai_generate`, `ai_embed`, `ai_classify`

**Web3** — `web3_wallet`, `web3_sign`, `web3_verify`, `web3_keccak`,
`web3_balance`, `web3_send`

Things that do not do what their name says, worth knowing before trusting a
result:

- **`keccak` is not Keccak-256.** It returns SHA-256 and prints
  `[keccak256] ... (using SHA256 approximation)` when it does. Anything
  depending on Ethereum-compatible hashing cannot use it. `sha256` is genuine.
  `web3_keccak` is a separate host function: it reaches a node's `web3_sha3`
  when one is configured, which *is* Keccak-256, and falls back to SHA3-256 with
  a warning when one is not.
- **The `web3.*` functions reach a chain only if you point them at one.** With
  no `ASTRIXA_WEB3_RPC_URL` they are constants from this process, and the banner
  says so. See below.
- **`web3.verify` cannot be called, and this is a compile error rather than a
  runtime failure.** It is a message and a signature, both source-level strings; a
  literal is a `(ptr, len)` pair and a host string is one pointer, and no single
  import signature accepts both. Verifying a signature properly is secp256k1
  `ecrecover`, which JSON-RPC does not expose anyway. The host function is still
  here and is still wired up — it is simply not reachable from ASTRIXA, which is
  why its always-1 implementation in the secure runtime could look harmless.
- **A balance is truncated to 32 bits** because that is what the builtin returns
  and a balance is 256-bit wei. The runtime announces it when it happens.

## Web3 provider

`runtime/web3_provider.js` is the local/live split for chain answers, in the same
shape as `ai_provider.js`. Set `ASTRIXA_WEB3_RPC_URL` and the six functions make
real JSON-RPC calls; leave it unset and they are local constants. The runtime
prints which, before the program runs:

```
🔗 Web3 provider: live (http://127.0.0.1:8545)
   local regardless of mode: web3.verify
   balances are 256-bit and this builtin returns one 32-bit integer, so a live balance is truncated. The runtime says so when it happens.
```

| Env var | Default | |
|---|---|---|
| `ASTRIXA_WEB3_RPC_URL` | unset | unset ⇒ local constants. Set ⇒ live JSON-RPC |
| `ASTRIXA_WEB3_ADDRESS` | the node's first account | for `web3.wallet` and a default `web3.balance` |
| `ASTRIXA_WEB3_TIMEOUT_MS` | `15000` | |
| `ASTRIXA_WEB3_MOCK_WALLET` | a fixed `0x…` address | the local answer |
| `ASTRIXA_WEB3_MOCK_BALANCE` | `1000000000000000000` | the local answer, in wei |
| `ASTRIXA_WEB3_MOCK_SIGN` | SHA-256 of the message | the local answer — **not a signature** |
| `ASTRIXA_WEB3_MOCK_SEND` | derived from the transaction | the local answer |

**A configured provider never falls back to the local answers.** An unreachable
endpoint, a node that refuses, and an HTTP error all fail the program, and no
value is reported. The fallback would be a balance invented underneath a workflow
that believed it had consulted a chain.

`web3.wallet` → `eth_accounts`, `web3.sign` → `personal_sign`, `web3.balance` →
`eth_getBalance`, `web3.send` → `eth_sendTransaction`, `web3.keccak` →
`web3_sha3`. `web3.verify` is local in both modes and is not callable.

None of this deploys anything: nothing emits EVM bytecode, so there is no contract
to send. The provider is the plumbing, not the product.

---

## What `run_secure.js` adds

The same set, minus the two legacy aliases, **plus** `fs_read`, `fs_write` and
`fs_delete`. Every string-taking function bounds-checks `(ptr, len)` before
reading, so a program cannot use `string_eq` to probe memory outside its own
region.

Capabilities are named strings, and the default set is `{io.print}` only.
Anything else is denied with a `SecurityError` until you ask for it:

| Env var | Grants |
|---|---|
| `ASTRIXA_ALLOW_FS_READ` | `fs.read` |
| `ASTRIXA_ALLOW_FS_WRITE` | `fs.write` |
| `ASTRIXA_ALLOW_FS_DELETE` | `fs.delete` |
| `ASTRIXA_ALLOW_PROCESS_EXIT` | `process.exit` |
| `ASTRIXA_ALLOW_WEB3` | `web3` |
| `ASTRIXA_ALLOW_NETWORK` | `net.http` |
| `ASTRIXA_CAPABILITIES` | a raw comma-separated list — the only way to reach `io.input`, `fs.stat`, `net.connect`, `net.listen`, `process.exec`, `crypto.sign`, `crypto.verify`, `mem.unsafe` |

There are no network host functions. The only egress paths are
`ai_provider.js` and `web3_provider.js`, each handed an authorizer callback that
requires `net.http`. That check runs **per request**, not once at startup, so a
program without the capability fails at the call that would have left the machine
— and CI asserts that no value is printed when that happens. A live Web3 call
without `net.http` is refused rather than answered from the local constants,
which is the case that matters: the alternative is a balance invented under a
program that thought it had reached a chain.

Not gated, though it may look like it should be: `panic` (deliberate — a program
must always be able to fail loudly), the math and time functions, the three
crypto functions, `len` and `string_eq`.

---

## Where AI answers come from

The runtime prints which provider answered, **before** the program runs, so a
transcript records whether a verdict came from a model or from a constant:

```
🧠 AI provider: mock (no ASTRIXA_AI_API_KEY set; answers are constants from this process)
```

| Variable | Default | Effect |
|---|---|---|
| `ASTRIXA_AI_API_KEY` | unset | unset ⇒ the local mock. Set ⇒ live calls |
| `ASTRIXA_AI_BASE_URL` | `https://api.openai.com/v1` | any OpenAI-compatible endpoint |
| `ASTRIXA_AI_MODEL` | `gpt-4o-mini` | for `generate` |
| `ASTRIXA_AI_EMBED_MODEL` | `text-embedding-3-small` | for `embed` |
| `ASTRIXA_AI_CLASSIFY_LABELS` | `positive,negative,neutral` | a `classify` answer outside this set is an error |
| `ASTRIXA_AI_TIMEOUT_MS` | `15000` | |
| `ASTRIXA_AI_MOCK_CLASSIFY` | `positive` | the mock's verdict |
| `ASTRIXA_AI_MOCK_GENERATE` | quotes the prompt back | the mock's generated text |

**A configured provider never falls back to the local answers.** A transport
error, a non-2xx, or a body that is not JSON raises `AiProviderError` and the
program fails. A workflow must not approve a transaction on a verdict the
runtime invented and leave a transcript that looks like a real one.

`classify` is hardened at both ends: the request instructs the model to reply
with exactly one word from the label list, and the answer is normalised
(trimmed, lowercased, trailing punctuation stripped) and then **rejected** if it
is still not one of the configured labels. A verdict the program cannot
interpret never quietly takes the other branch of a comparison.

Live calls are made by `curl` in a subprocess and waited on. WebAssembly imports
are synchronous and Node has no synchronous HTTP client; `Atomics.wait` would
block the main thread and is rejected by Node, so a worker-thread runtime would
be needed to remove it. That is why a live provider is opt-in behind an
environment variable rather than the default.

---

## Troubleshooting

**`wat2wasm not found`**
`run.js` shells out to a bare `wat2wasm` when handed a `.wat` file, which is not
on `PATH` when WABT is installed the documented way. Convert it yourself and pass
the binary:

```bash
npx wat2wasm program.wat -o /tmp/program.wasm
node run.js /tmp/program.wasm
```

**`Import #N "env" "x"` not satisfied**
The program called a builtin the runtime does not provide. `run.js` has no `fs.*`
and `run_secure.js` has no legacy `print`/`println`. Check the tables above.

**The program prints a small integer where text was expected**
That is an address. The value is a host string and lowering chose the int import
rather than the `*_cstr` one. This should not happen; `compiler/tests/execution.rs`
guards against it.

**A live AI call is refused**
It needs `net.http`, which under `run_secure.js` means `ASTRIXA_ALLOW_NETWORK=1`.
The refusal is intentional — it is the call that would have left the machine.

---

## Adding a builtin

The registry and the runtime have to agree, or the two drift and a program
prints an address instead of its text. `compiler/src/stdlib.rs` has a test,
`every_specialised_builtin_is_in_the_registry`, that fails when a builtin
lowering and codegen handle is missing from `STDLIB_FUNCTIONS`.

1. Add the entry to `STDLIB_FUNCTIONS` in `compiler/src/stdlib.rs`, with an
   accurate `return_type` — `"string"` means a host string (one pointer), and
   that field is what lowering reads to pick a print import.
2. Add the import declaration in `generate_import()` in
   `compiler/src/codegen/wasm.rs`.
3. Add the implementation under `env` in `runtime/run.js`, and in
   `runtime/run_secure.js` if it should be gated.
4. If it should be gated, add the capability and its `ASTRIXA_ALLOW_*` variable in
   `run_secure.js`.

---

## See also

- [Language reference](../docs/STATUS_REFERENCE.md) — what the language supports
- [Roadmap](../docs/ROADMAP.md) — including why the Web3 primitives are mocks
- [Getting started](../docs/getting-started.md)
