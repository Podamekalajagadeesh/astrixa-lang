# ASTRIXA ROADMAP

**Vision: one language and runtime for AI-assisted Web3 logic that is statically
typed, reproducible, and visibly attributable to a model or to a local
computation.**

---

## How to read this file

Every status below was checked against the code, not against an intention. Where
a feature is marked working, there is a command that exercises it. Where it is
marked missing, there is a reason.

This file previously marked versions 0.1 through 0.3 **✅ COMPLETE** while
listing ENS resolution, multi-chain support, EVM bytecode generation, an HTTP
server with routing and middleware, native/contract/web compilation targets,
find-references, and a package registry with dependency resolution. None of those
existed. Several of the crates did not compile. A roadmap in which everything is
finished is not a planning tool, so this one is organised around what the code
does and is rewritten whenever that changes.

To re-verify a claim yourself:

```bash
# Does it compile and produce a valid module?
./compiler/target/debug/astrixa some.ax && npx wat2wasm some.wat -o /tmp/some.wasm

# Does the whole toolchain still hold together?
cargo test  --manifest-path compiler/Cargo.toml
cargo test  --manifest-path lsp/Cargo.toml
cargo clippy --manifest-path astrixa-cli/Cargo.toml --all-targets -- -D warnings
```

A feature counts as working when all three hold: a test covers it, CI runs that
test, and the test asserts on behaviour rather than on a substring.

---

## Current status

**Version:** 0.1.0 (pre-release)
**Tests:** 90 compiler, 5 language server, 0 CLI
**CI:** 4 jobs — compiler, language server, CLI, runtime — all gating
**Coverage measurement:** none configured, so no coverage claim is made

---

## What works today

### Compiler

| Stage | State | Where |
|---|---|---|
| Lexer | ✅ | `compiler/src/lexer.rs` |
| Parser | ✅ | `compiler/src/parser.rs` |
| Type checker | ✅ | `compiler/src/typechecker.rs` |
| IR lowering | ✅ | `compiler/src/lowering.rs` |
| Optimisation (const fold, DCE, inline) | ✅ always on | `compiler/src/opt/` |
| WebAssembly text codegen | ✅ | `compiler/src/codegen/wasm.rs` |
| One pipeline entry point | ✅ | `compiler/src/pipeline.rs` |

Every consumer — the `astrixa` binary, the CLI, the tests — goes through
`pipeline::compile_to_wat`. That is deliberate: an earlier version had two
hand-assembled pipelines, and the untyped one produced modules that failed
WebAssembly validation while reporting success.

### Language

Implemented: functions with untyped parameters, `let`, assignment, `if`/`else`,
`while`, early `return`, `+ - * / %`, `== != < <= > >=`, `//` and `/* */`
comments, `print`, `println`, and comparisons in conditions.

Types are inferred. There is nowhere to write one: `let x: i64 = 5` is a syntax
error.

### Standard library

Callable, with host implementations in `runtime/run.js` and `runtime/run_secure.js`:

- **Core** — `print`, `println`, `panic`, `exit`, `input`, and `len`
- **Math** — `abs`, `pow`, `sqrt`, `min`, `max`, `rand`
- **Time** — `time`, `sleep`
- **Crypto** — `hash`, `sha256`, `keccak`
- **AI** — `ai.generate`, `ai.embed`, `ai.classify`
- **Web3** — `web3.wallet`, `web3.sign`, `web3.verify`, `web3.keccak`,
  `web3.balance`, `web3.send`
- **Filesystem** — `fs.read`, `fs.write`, `fs.delete` (capability-gated)

Three notes, because the names mislead:

- **`len` rejects a string literal.** A literal is compiled to a `(ptr, len)`
  pair while `len` takes a single pointer, so `len("abc")` is a compile error and
  the length is already known anyway. `len(ai.generate("x"))` works, because
  that is one NUL-terminated pointer.
- **`keccak` is not Keccak-256.** It returns SHA-256 and the runtime prints
  "using SHA256 approximation" when it does. Ethereum compatibility is not
  there. `sha256` is genuine.
- **The `web3.*` functions are mocks.** `web3.balance` returns a hardcoded
  1 ETH, truncated to 32 bits. They exist to exercise the calling convention,
  not to reach a chain.

Crypto functions are called **bare** — `sha256("x")`. The `crypto.sha256(...)`
form that appeared in older documentation is not a valid call and is now a
compile error.

### AI

`ai.*` has two backends and the runtime says which one answered, before the
program runs:

- **Local** (default) — deterministic constants from the runtime process, so the
  same input always produces the same output
- **Live** — any OpenAI-compatible endpoint, via `ASTRIXA_AI_API_KEY` and
  `ASTRIXA_AI_BASE_URL`

A configured provider that fails raises an error. It never quietly falls back to
a local answer, because a transcript that cannot distinguish a model's verdict
from a constant is not evidence of anything.

The live path shells out to `curl` and waits. WebAssembly imports are
synchronous and Node has no synchronous HTTP client, so this is a process per
call. It is why a live provider is opt-in behind an environment variable.

### Runtimes

- `runtime/run.js` — the open runtime
- `runtime/run_secure.js` — capability-gated. A live AI call requires
  `net.http`; without it the call is refused and no decision is reported.

### Toolchain

- **CLI** (`astrixa-cli`) — `new`, `build`, `run`, `add`, `remove`, `list`,
  `templates`, `init`, `check`, `clean`
- **Language server** — hover, completion, diagnostics, document symbols,
  go-to-definition
- **VS Code extension** — syntax highlighting and an LSP client
- **Browser playground** (`playground/`) — the real compiler as WebAssembly,
  running in the page. Compiles, instantiates and runs there; nothing is
  uploaded. Static files, so any host serves it. Verified in headless Chrome by
  `scripts/verify_playground.mjs`, in CI

---

## Designed but not built

The design exists as a document or a stub. None of it is callable.

| Area | Design artifact | Note |
|---|---|---|
| Module system | `compiler/src/loader.rs`, RFC 0003 | Resolves now, and `export` is enforced — but only integer logic crosses a module boundary, and the other `stdlib/*.ax` files do not parse |
| Async/await | `rfcs/0002-async-model.md` (Draft) | no syntax, no runtime |
| Smart contracts | `rfcs/0003-smart-contract-subset.md` | compiles only in the sense that the syntax is rejected; nothing emits EVM |
| JSON, networking | `stdlib/json.ax`, `stdlib/net.ax` | interface sketches in files nothing parses. Calling them is a compile error |
| Broader stdlib surface | `stdlib/*.ax` | 9 files declaring APIs with no host functions behind them. `web.ax` declares handlers as `handler: fn`, and the language has no function type |
| Package registry | — | `add`/`remove`/`list` work against the local filesystem only. `--version` is recorded and ignored, because there is no registry to resolve it against |

**Five of the eleven files in `examples/` do not compile**, because of typed
parameters, array literals, `print` with several arguments, or a module that does
not exist. They are listed in `KNOWN_UNCOMPILABLE_EXAMPLES` in
`compiler/tests/wat_validity.rs`, and that test fails both when an unlisted
example breaks and when a listed one starts compiling — so the gap is tracked
rather than hidden. `main.ax` left the list when `import` started resolving.

---

## Not started

No code, no design document. Listed so the gap is explicit.

ENS resolution · multi-chain (Polygon, Arbitrum, Solana, Aptos, Cosmos) · event
listening and logs · EVM bytecode generation · gas metering · native and
contract compilation targets · HTTP server, routing, middleware, CORS · real
Web3 RPC access · objects and field access · 64-bit integers · freeing array
memory · closures and first-class functions · generics, traits ·
pattern matching in practice · nullability · sum types · `try`/`catch` ·
macros · concurrency · find-references in the LSP · debugger · profiler ·
benchmark suite · performance regression testing · security audit

---

## Ordered by dependency, not by version

The previous roadmap advanced by calendar quarter, which is how work that
depended on other work got marked done anyway. This sequence is ordered by what
unblocks what.

**1. Make the language usable for real programs**
Done so far: `for` loops, `break`/`continue`, logical operators (`&&`, `||`,
`!`) that short-circuit, arrays of integers, type annotations, an optional
statement terminator, and imports that can be called without qualifying. Still
missing: objects and field access, wider integers, string locals as values, and
freeing array memory. Each of the five examples that do not compile is blocked on
one of the first three, or on something no module defines;
`compiler/tests/wat_validity.rs` names which, and fails if the list goes stale.

**2. Let text cross a function boundary — done for modules, not for functions**
`import` now resolves, `export` is enforced, an imported function can be called
with or without its module name, and modules compose integer logic;
`stdlib/math.ax` and `stdlib/risk.ax` are real. What is still missing is the
reason a module cannot be a general library: a function returns one `i32` while a
string literal is a `(ptr, len)` pair, and parameters are all typed as integers.
A module can therefore do arithmetic and nothing else. Fixing that means
choosing a representation for text in a return value and a parameter, which is a
language decision rather than a compiler one.

**3. Correct the remaining docs**
Done for the crypto naming and for `GAS_MODEL.md`, which is now marked
historical. Still to audit: `AI_PRIMITIVES.md`, `CLI_REFERENCE.md`,
`STDLIB_QUICKSTART.md` and `PACKAGE_MANAGER_TUTORIAL.md`, which predate the
current toolchain. For each, either bring it in line or mark it historical —
`docs/ROADMAP.md` and `docs/STATUS_REFERENCE.md` are the two that are load-bearing.

**4. Test depth**
The CLI has no tests; the compiler's 90 cover the pipeline well and the LSP's 5
cover the protocol. Add coverage measurement before making any coverage claim.

**5. The Web3 story, decided honestly**
Either reach a chain, or say plainly that the Web3 primitives are mocks. The
current state is the worst of both: documented as a feature, implemented as
fixtures.

**6. Async**
Only after 1–5, and only if a real workflow needs it. RFC 0002 is still Draft.

---

## Release philosophy

- Stability over features — working code today works tomorrow
- Predictable releases — one minor version, cut deliberately
- Community-driven — RFCs shape the language
- No surprises — changes documented and telegraphed

A version is released when its tests pass in CI and its documentation matches
the code. A version is not complete because a date arrived.

---

## Governance

Real and in place:

- `docs/GOVERNANCE.md` — governance structure
- `rfcs/RFC_PROCESS.md` — every language change goes through an RFC
- `rfcs/0001-language-vision.md` — Accepted
- `rfcs/0002-async-model.md` — Draft
- `rfcs/0003-smart-contract-subset.md` — Accepted

Not in place: core team formation, community channels.
