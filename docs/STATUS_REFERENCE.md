# ASTRIXA Status Reference — What Works, What Doesn't

Use this document to understand the current state of each ASTRIXA feature. Last
updated: v0.2.0-dev.

Every claim below was checked against the code. Where a feature is described as
working, a test exercises it and CI runs that test. Where it is described as
missing, there is a reason. `docs/ROADMAP.md:23` has the commands to re-verify
any of it yourself.

---

## 📊 Feature Status Overview

| Feature | Status | Production Ready? | Notes |
|---------|--------|-------------------|-------|
| **Core Language** | ✅ Alpha | ⚠️ Experimental | Functions, variables, control flow, loops, arrays |
| **Type System** | ✅ Working | ⚠️ Alpha | Static typing with inference; no generics, no structs |
| **WebAssembly** | ✅ Working | ✅ Yes | Full compilation pipeline |
| **Standard Library** | ✅ Partial | ⚠️ Basic only | 29 host builtins; 2 of 11 `.ax` modules parse |
| **Smart Contracts** | 🚧 Not implemented | ❌ No | No `contract`, no `state`, no `msg.sender`, no EVM |
| **AI Operations** | ✅ Mock + live provider | ⚠️ Limited | OpenAI-compatible; mock when offline, and it says so |
| **Web Server Runtime** | 🚧 Not implemented | ❌ No | Design only; `stdlib/web.ax` does not parse |
| **Package Manager** | ⚠️ Local only | ❌ No | `add`/`remove`/`list` work; no registry, version ignored |
| **VS Code Extension** | 🚧 Compiles | ❌ No | ~420 lines; built in CI, but not published and not launched against a real editor |
| **Language Server (LSP)** | ✅ Working | ⚠️ Limited | Hover, completion, diagnostics, symbols, go-to-definition — all textual, and checked against the compiler by `lsp/tests/differential.rs` |

---

## ✅ Core Language Features

### What's Implemented

- **Functions** (`fn name(params) { ... }`). Parameters may be annotated or left
  to inference; the parentheses are optional
- **Variables** (`let x = 10`) and assignment (`x = 2`)
- **Control Flow** — `if`/`else`, `while`, and `for i in a..b { }`. The range is
  half-open, so `0..4` runs four times
- **`break` and `continue`** — in any loop, including nested ones. `break` leaves
  the innermost loop only; `continue` in a `for` still advances its variable
- **Imports without qualification** — after `import "math"`, `add(1, 2)` and
  `math.add(1, 2)` both work. A function the program declares itself wins over an
  import of the same name; a name two modules both export has to be qualified
- **Arrays** — literals `[1, 2, 3]`, reads `a[i]`, writes `a[i] = v`, and passing
  one to a function. Integers only. An array is an address in linear memory and is
  allocated by a bump allocator written in WebAssembly, so no host function is
  involved and every runtime works unchanged
- **Optional statement terminator** — a `;` after a statement is accepted and
  means nothing. Statements are otherwise read by looking for the next keyword or
  `}`, so both spellings of the same program behave identically
- **Type annotations** — `fn total(xs: Array, n: Int)` and `let t: Int = 0`. The
  names are `int`, `float`, `bool`, `string`, `array`, in any capitalisation. An
  annotation is the type, and is checked at every use; without one, a parameter
  still has its type inferred from the calls that reach it
- **Operators** — arithmetic (`+ - * / %`), comparison (`== != < <= > >=`), and
  logical (`&& || !`). `&&` and `||` short-circuit, so `n != 0 && 100 / n > 1`
  does not divide by zero
- **Comments** (single-line `//`, multi-line `/* */`)
- **Booleans and `if`/`while` conditions** — the result of a comparison
- **Early `return`** from any function
- **`panic("message")`** — aborts with a message
- **`import`** — resolves a module and inlines its functions; see the caveat
  below

### What's NOT Implemented

- ❌ `&&` and `||` do not return the operands as some languages do; both produce
  0 or 1
- ❌ No `else if` chain sugar, and no labelled `break`/`continue` — there is no
  way to leave two loops at once
- ❌ Arrays hold integers only, and do not nest: `[1, "two"]` and `[[1]]` are both
  rejected. A string is a `(ptr, len)` pair and a slot holds one value, so there is
  no representation for text in an array yet
- ❌ Array indices are not checked. `a[99]` on a three-element array reads
  whatever is in memory past the end rather than failing, and there is no
  `len(a)` to compare against
- ❌ A parameter with no annotation is typed by its callers, so its type depends on
  where it is called from. An annotation removes the guesswork; a default for
  unannotated parameters does not

- ❌ No 64- or 256-bit integers. `u64` and `u256` are unknown type names, and an
  address is not a type
- ❌ No objects. `a.b` is module access, so there is no way to read a field such
  as `msg.sender` or to have a `state` map keyed by string
- ❌ The array allocator never frees. Memory is handed out and not returned, so
  allocating in a loop grows the heap until it runs out. It does call
  `memory.grow`, so it will not silently corrupt anything first
- ❌ `let x: i64 = 5` and `u64`/`u256` — `i64` is an unknown type name. The names
  that exist are `int`, `float`, `bool`, `string`, `array`
- ❌ `len` on a string literal. A literal is a `(ptr, len)` pair and `len` takes
  one pointer; the length is already known at compile time. `len` on a string the
  host returned does work
- ❌ `println` of an array. The print builtins take a string or an integer
- ❌ Functions as values. `twice(inc, 5)` is **rejected at compile time** with a
  message saying so. It used to pass the type check and then produce a module
  that failed WebAssembly validation, because the checker has no function type to
  compare a callee against and lowering emitted a call to a function nobody had
  declared
- ❌ Async/await (RFC 0002 is still a Draft; no syntax, no runtime)
- ❌ Closures with captured state
- ❌ Higher-order type system (generics, traits)
- ❌ `match` with a block body. `match x { 5 => println(1) _ => println(2) }`
  parses and compiles; `5 => { println(1) }` is a syntax error
- ❌ `try`/`catch`. The syntax parses and the try body runs, but control is never
  transferred out of a WASM call, so the catch body is only ever reached as dead
  code. A real implementation needs an exception-handling proposal, or panics
  lowered to a status code and tail-dispatched in the caller
- ❌ `contract`, `state`, `msg.sender`. See below — the keyword is not recognised
- ❌ Macros

### Two caveats worth reading before trusting an example

**`import` resolves, but only integer logic can cross a module boundary.** Both
spellings work, `import math` and `import "math"`. A module's `export`ed
functions are callable as `math.name(...)`; a plain `fn` stays private to the
module that declares it, and an importing program cannot reach it. Modules may
import other modules. Resolution searches beside the file being compiled, its
`stdlib/`, and up to three parent directories, so it does not depend on the
working directory.

What does not cross is text. A function returns one `i32` while a string literal
is a `(ptr, len)` pair, and a function's parameters are all typed as integers, so
a module function cannot take or return a string. Every function in
`stdlib/math.ax` and `stdlib/risk.ax` is therefore integer-valued. The other
`stdlib/*.ax` files are interface sketches written in syntax the language does not
have, and each is blocked on a *different* thing: `export type X { }` in four of
them, `fn Name::new()` with no associated functions in two, `-> (string, string)`
with no tuples in one, and a `?:`-style operator in one. None of them is blocked
on the return annotation any more — RFC 0008 added `-> type` — which is worth
recording because for several revisions "9 of 11 stdlib files do not parse" was
quoted here as a limitation of the *module system*, and it was one missing grammar
production wearing the wrong label.

**String locals are not general-purpose values.** A string literal is compiled to
a `(ptr, len)` pair of `i32`, but a local holds one slot, so the pair does not
survive being stored. A string can be passed in an argument position or compared
against a literal; binding one with `let` and using it later does not work. The
shipped example compares the classifier's verdict inline for this reason.

**`contract` is not a keyword, and contract syntax is a compile error.** This used
to be worse than an error: the parser skipped unrecognised top-level tokens, so
`contract C { fn transfer() {...} }` compiled to the same module as writing `fn
transfer` at the top level, with no contract and no complaint. It now fails with a
message saying the contract language is absent:

```text
SyntaxError in app.ax:1
'contract' cannot start a declaration
help: there is no contract language: 'contract', 'state' and 'msg.sender' are not
implemented, so a contract body is not read as declarations. The examples that
need them are in examples/wip/, each with what it waits on
```

Inside a contract body, `state balance: u256` is a type error (`balance` is not
defined) and `msg.sender` is a syntax error (`a.b` is module access, so the parser
expects `(` after the module name). The five examples that want these are
quarantined in [`examples/wip/`](../examples/wip/README.md), each with the
specific thing it is waiting on, and `KNOWN_UNCOMPILABLE_EXAMPLES` in
`compiler/tests/wat_validity.rs` fails if that list goes stale in either
direction.

**A function written with a return type annotation does not compile.** The
language lets a *parameter* be annotated (`fn add(a: int, b: int)`) but has no
`-> type` syntax for a return, and `-> int` is a natural thing to reach for. That
too used to compile: the parser found `->` where the body should start, produced
an empty body, and skipped the rest as unrecognised tokens, so every such
function compiled to `i32.const 0; return`. Both example packages are written
that way, and between them twelve functions returned zero. Requiring a body turns
that into an error that names the annotation.

### Limitations

- **No recursion limit checks** — Deep recursion can overflow the stack
- **No tail-call optimization** — Tail-recursive functions won't be optimized
- **Single-threaded** — No concurrent execution
- **Limited memory management** — WASM linear memory only

---

## ✅ Type System

### What works

- **Static type checking** — type errors are caught at compile time
- **Type inference** — for a `let` with no annotation, and for a parameter with
  no annotation, from the calls that reach it
- **Optional annotations** — `fn f(n: int, xs: array)`, `fn f(p: Point)` and
  `let t: int = 0`. The five primitive names are `int`, `float`, `bool`, `string`,
  `array`, in any capitalisation, plus any declared record. An unrecognised name
  is a type error listing what exists, so `let x: i64 = 5` and `let a: Address =
  5` are both refused
- **Core types**: `Int`, `Bool`, `String` (as a `(ptr, len)` pair), `HostString`
  (one pointer to host memory), `Array`, `Float`, `Record(name)`, `Void`
- **Records** — `struct Point { x: int, y: int }`, `Point { x: 3, y: 4 }`, `p.x`
  and `p.x = 10`. See `rfcs/0004-records-and-field-access.md`
- **Collections**: arrays of integers

The split between `String` and `HostString` is the one that matters in practice.
A literal is a pair; a host function that returns text returns one pointer.
Lowering picks a different `print` import for each, and getting it wrong prints
an address instead of the text.

A record is nominal and referenced. Two declarations with the same fields are
different types, and `let q = p` binds the same block rather than copying it, so
a write through `q` is visible through `p` — there is no ownership and no borrow
checking. Every field is annotated, because a field's position in the block is
its address, and a literal must name every field rather than defaulting a missing
one to zero. See the RFC for why each of those was chosen.

### What's NOT Implemented

- ❌ Generic types (`Array<T>`, `Map<K, V>`)
- ❌ Union types (`Type1 | Type2`)
- ❌ Nullable types
- ❌ Methods, `self`, `this`, or a `contract` declaration. `contract` is not a
  keyword, so contract-shaped source is a syntax error rather than a contract —
  but a *record* is now a real thing, which is the substrate a contract needs
- ❌ Ambient values such as `msg` or `tx`. A record field read is all that is
  missing; nothing supplies one
- ❌ String-keyed maps, and text in a field or an array element — one slot, and a
  string is a `(ptr, len)` pair
- ❌ Arrays of records. `a[0]` is typed an integer, so `[P { x: 1 }][0].x` is
  refused rather than reading a field of an integer
- ❌ Enum types
- ❌ Type classes/traits
- ❌ `Address` and `U256`. Both are unknown type names: `let a: Address = 5` is a
  type error that lists what exists
- ❌ 64- and 256-bit integers
- ❌ Freeing a record or an array. The allocator is a bump with no `free`, so a
  record built in a loop exhausts memory
- ❌ Arithmetic on `Float` or `Bool`. `1.5 + 1.5` is a type error, and `true ==
  true` is too — comparisons accept two integers or two text operands. A `float`
  annotation parses and then has almost nothing you can do with it
- ❌ `print`/`println` of a `Float`, an `Array` or a `Record` — the builtins take
  a string or an integer

### Type Safety Guarantees

```astrixa
let x = 10
x = "hello"    // ❌ TypeError: cannot assign String to variable of type Int
```

The checker reports every type error it finds rather than stopping at the first.
Parse failures are a single error, so the behaviour differs by stage.

**What the guarantee does not cover:** array indices are not checked at all.
`a[99]` on a three-element array reads whatever is in memory past the end rather
than failing, and there is no `len(a)` to compare against.

---

## ✅ WebAssembly Support

### What's Implemented

- **Full Compilation Pipeline**: `.ax` → AST → IR → WebAssembly *text*
- **Execution Targets**:
  - Node.js runtimes (`runtime/run.js`, `runtime/run_secure.js`)
  - Browser, via the playground in `playground/` — the compiler runs in the page
    as WebAssembly and nothing is uploaded
  - Embedded systems (any WASM runtime)
- **Memory Model**: Linear memory, exported by the module and read by the host
- **Deterministic Execution** — same input, same output, *unless* a live AI
  provider is configured, which is what the runtime's banner is for

### Note on the compiler's output

`astrixa` emits WebAssembly **text** (`.wat`), not binary. The runtime executes
binary, so `wat2wasm` sits between them. There is no committed `.wasm` in this
repository — it is a build artifact, and a fresh clone does not have one.

`compiler/tests/wat_validity.rs` runs `wasmparser::Validator` over the generated
modules, because `wat::parse_str` only encodes and would accept a module that
then fails validation.

### Limitations

- **No Streaming/SIMD** in current version
- **Single Linear Memory** — No segmented memory
- **No Direct DOM Access** — From browser WASM

---

## ✅ Standard Library

### AI builtins (`ai`)

These are host builtins compiled to WASM imports, not `.ax` modules —
`import "ai"` does not work, and `stdlib/ai.ax` is a design sketch that does not
parse.

**Implemented — three functions, no more:**
- `ai.generate(text)` — generated text
- `ai.classify(text)` — one label from `ASTRIXA_AI_CLASSIFY_LABELS`
- `ai.embed(text)` — embedding, as bracketed vector text

Each returns a **host string**: one pointer to a NUL-terminated buffer, not the
`(ptr, len)` pair a literal compiles to. That distinction is why the compiler
asks the host for its length before comparing the verdict against a literal, and
why `print` picks a different import for it.

**Provider:**
- ✅ OpenAI-compatible endpoints (`ASTRIXA_AI_API_KEY` + `ASTRIXA_AI_BASE_URL`)
- ✅ Local constants when no key is set, so the compiler and runtime stay usable offline
- ✅ The runtime reports which one answered, before the program runs
- ✅ A configured provider that fails raises an error; it never falls back to local answers
- ✅ A classifier answer outside the configured labels raises an error
- ✅ `run_secure.js` requires the `net.http` capability (`ASTRIXA_ALLOW_NETWORK=1`) for a live call

**NOT Implemented:**
- ❌ `ai.sentiment`, `ai.tokenize`, `ai.model`, `ai.infer` — `docs/AI_PRIMITIVES.md`
  documents all four. `ai.model(...)` is a compile error
- ❌ Anthropic Claude as a first-class provider (an OpenAI-compatible gateway works)
- ❌ Fine-tuning
- ❌ Vector database integration
- ❌ Streaming responses
- ❌ Per-call model selection — the model comes from the environment

**Known limitation:** WebAssembly imports are synchronous and Node has no
synchronous HTTP client, so a live call is made by `curl` in a subprocess and
waited on. That is a process per call, and it is why a live provider is opt-in
behind an environment variable rather than the default. `Atomics.wait` would block
the main thread and is rejected by Node, so a worker-thread runtime would be
needed to remove it.

**Important:** With no key set, AI operations are **deterministic** — they
return constants from the runtime process, so the same input always produces the
same output. Setting `ASTRIXA_AI_API_KEY` makes the same calls non-deterministic
and network-dependent; the runtime banner is what tells the two apart in a
transcript.

### Web3 builtins (`web3`)

**These reach a chain when one is configured, and are named as constants when one
is not.** `ASTRIXA_WEB3_RPC_URL` decides, and the runtime prints which before the
program runs. A configured provider never falls back: an unreachable endpoint or
a node that refuses fails the program rather than answering from a constant,
because a workflow must not approve a transaction against a fabricated balance.

| Builtin | Live (`eth_*` via JSON-RPC) | Local |
|---|---|---|
| `web3.wallet()` | `eth_accounts` | a fixed `0x…` address |
| `web3.sign(text)` | `personal_sign` | SHA-256 of the message, **which is not a signature** |
| `web3.verify(msg, sig)` | — | **cannot be called; a compile error** |
| `web3.keccak(text)` | `web3_sha3`, genuine Keccak-256 | SHA3-256, and the runtime says it is approximating |
| `web3.balance(addr)` | `eth_getBalance` | 1 ETH, truncated to 32 bits and announced |
| `web3.send(text)` | `eth_sendTransaction` | a hash derived from the transaction |

Three limits are worth reading before trusting any of it:

- **No transaction is ever deployed.** `eth_sendTransaction` reaches a node, but
  nothing emits EVM bytecode, so there is no contract to deploy and no gas to
  meter. The provider is real; the thing a chain would run is not built.
- **`web3.verify` is refused at compile time.** A message and a signature are both
  source-level strings, but a literal is a `(ptr, len)` pair and a host string is
  one pointer, so no single import signature accepts both. It is called out
  because the secure runtime's version returned 1 for every input, and the only
  reason that looked harmless is that the call never assembled.
- **A balance is truncated to 32 bits** — 256-bit wei does not fit — and the
  runtime announces it, because a truncated balance compared against a limit is
  not a comparison against the account.

`chain.id`, `chain.name`, `msg.sender`, `msg.value`, `msg.data`, `tx.hash` and
`tx.timestamp` are listed in older documentation. **None of them exist.**
Reading a field is now possible — RFC 0004 added `p.x` — but nothing supplies
these, so they are unresolved names rather than syntax errors.
`a.b` is a module-qualified call when a parenthesis follows and a field read when
one does not.

**NOT Implemented:**
- ❌ Contract deployment or interaction. `eth_sendTransaction` reaches a node, but
  nothing emits EVM bytecode, so there is no contract to deploy
- ❌ Events/logs
- ❌ Storage persistence
- ❌ A `chain` or `msg` module. `msg.sender` and `tx.timestamp` are fields on
  ambient values, and nothing supplies those values yet

### Crypto

**Implemented:**
- `sha256(data) -> String` — SHA-256 hashing. Genuine; verified against a known digest
- `keccak(data) -> String` — **not** Keccak-256. It returns SHA-256, and the
  runtime prints "using SHA256 approximation" when it does. Anything depending
  on Ethereum-compatible hashing cannot use this
- `hash(data) -> String` — the same approximation

Crypto is called **bare**. The `crypto.sha256(...)` form that appeared here
before is not a valid call and is now a compile error. `stdlib/crypto.ax`
describes a wider API — `md5`, `blake2b`, `hmac_sha256`, `sign`, `verify`,
`recover_key`, `generate_keypair` — none of which exists.

**NOT Implemented:**
- ❌ Real Keccak-256 from the bare `keccak` builtin. `web3.keccak` reaches a
  node's `web3_sha3` when one is configured, which *is* Keccak-256; without one
  it falls back to SHA3-256 and says so, because SHA3-256 is a different function
  and a local hash will not match a chain's
- ❌ Signature verification. `web3.sign` reaches a node's `personal_sign` when one
  is configured, and returns SHA-256 of the message when one is not — which is
  not a signature. `web3.verify` cannot be called at all and is a compile error:
  a message and a signature are both strings, and the two string representations
  do not fit one import signature
- ❌ Encryption/decryption
- ❌ Key management

### Other builtins

**Working:** `print`, `println`, `panic`, `exit`, `input` (a stub that warns and
returns 0), `len`, and the maths `abs`, `pow`, `sqrt`, `min`, `max`, `rand`; the
time functions `time` and `sleep` (`sleep` is a no-op — a synchronous WASM import
cannot block).

**Filesystem:** `fs.read`, `fs.write`, `fs.delete` exist and work under
`runtime/run_secure.js` with the matching capability. `runtime/run.js` does not
provide them at all, so a program using `fs.read` fails to instantiate under it.

**Not implemented:** `io.read`, `json.parse`, `json.stringify`, `net.*`. The
`stdlib/io.ax`, `stdlib/json.ax` and `stdlib/net.ax` files describe APIs that do
not exist, and none of the three parses.

---

## 🚧 Smart Contracts — not implemented

There is no contract language. `contract`, `state`, `msg.sender`, `U256` and
`Address` are all absent, and nothing emits EVM bytecode. Contract-shaped source
is a compile error rather than a module that looks like a contract:

```text
SyntaxError in transfer.ax:1
'contract' cannot start a declaration
help: there is no contract language: 'contract', 'state' and 'msg.sender' are not
implemented, so a contract body is not read as declarations. The examples that
need them are in examples/wip/, each with what it waits on
```

It used to compile. The parser had no `contract` rule and skipped unrecognised
top-level tokens, so `contract C { fn f() {} }` produced the same module as
`fn f() {}` at the top level. The failure was silent and the output was
indistinguishable from a real contract, which is how an earlier version of this
document came to describe the contract language as a proof-of-concept.

**The five examples that want this are quarantined** in
[`examples/wip/`](../examples/wip/README.md), each with the specific missing
feature, and `KNOWN_UNCOMPILABLE_EXAMPLES` in `compiler/tests/wat_validity.rs`
fails both when an unlisted example breaks and when a listed one starts
compiling — so the gap is tracked rather than hidden.

There was gas metering in earlier versions. It was removed, because it measured an
interpreter that was also removed; `docs/GAS_MODEL.md` is kept and marked
historical.

---

## 🚧 Not implemented

### Web Server Runtime

**Status:** Design only. There is no HTTP server, no routing, no middleware.
`stdlib/web.ax` declares handlers as `handler: fn` — a function type the language
does not have — and does not parse.

**The intended shape, kept on the record rather than implied:**

```astrixa
// Intended syntax - not implemented
server {
    route GET "/" {
        return json({ message: "Hello" })
    }
}
server.listen(8080)
```

### Package Manager

**Status:** Works against the local filesystem. No registry.

**Shipped:**
- ✅ `astrixa add <name>` — records the dependency in `astrixa.toml` and copies
  the module in if it can find it
- ✅ `astrixa remove <name>` and `astrixa list`

**Not shipped:**
- ❌ No registry, so `--version` is recorded and ignored — there is nothing to
  resolve it against. `add` searches `./stdlib`, the project's own `modules/`,
  and `/usr/local/lib/astrixa/modules`, and creates a skeleton when it finds
  none, which is why the command warns "Package not found locally" and carries on.

### Package Manager

**Status:** Works against the local filesystem. No registry.

**Shipped:**
- ✅ `astrixa add <name>` — records the dependency in `astrixa.toml` and copies
  the module in if it can find it
- ✅ `astrixa remove <name>` and `astrixa list`
- ✅ A lockfile is written, and dependencies are checksummed with SHA-256

**Not shipped:**
- ❌ No registry, so `--version` is recorded and ignored — there is nothing to
  resolve it against. `add` searches `./stdlib`, the project's own `modules/`,
  and `/usr/local/lib/astrixa/modules`, and creates a skeleton when it finds
  none, which is why the command warns "Package not found locally" and carries on.
- ❌ No version constraints or conflict resolution
- ❌ Added modules are not actually compiled: `import` is parsed and dropped, so
  placing a file in `modules/` does not yet make its definitions visible

**Planned usage:**
```bash
astrixa add math-tools --version 1.0.0
```

**ETA for the registry:** v0.2.0 (Q2 2026)

### Advanced AI Integration

**Status:** The OpenAI-compatible provider is shipped. Everything below is not.

**Shipped:**
- ✅ OpenAI-compatible provider for `ai.generate`, `ai.classify` and `ai.embed`
- ✅ Tested against `runtime/test_support/stub_openai.js`, so the live path is
  covered in CI without an API key. Each test varies the stub's answer and
  requires the program's decision to change, so a transcript comparison could not
  pass

**Planned:**
- ❌ Anthropic Claude as a native provider
- ❌ Local LLM support (Ollama, llama.cpp) without a gateway
- ❌ Streaming responses
- ❌ Fine-tuning API

---

## ✅ Language Server

The server is a separate crate in `lsp/`, built with `tower-lsp` and spoken over
stdio. `lsp/tests/protocol.rs` starts the real binary and drives it through a
JSON-RPC session in CI, so the claims below are checked rather than intended.

**Working:**

- `initialize` advertises hover, completion, diagnostics, document symbols and
  go-to-definition
- **Hover** — signature, description and an example, for standard library builtins
- **Completion** — keywords, builtin functions, and module members after `ai.`,
  `web3.`, `crypto.`
- **Diagnostics** — pushed on open and change: malformed `fn` lines, `let` with
  no `=`, unmatched quotes, keyword typos, and best-practice hints
- **Document symbols** — outline of `fn`, `let` and `type`/`struct`
- **Go to definition** — resolves to the `fn` or `let` that declares a name

**Not implemented:**

- ❌ Go to definition does not resolve function parameters
- ❌ No cross-file navigation: the server only ever searches the open document
- ❌ No formatting, refactoring, or rename
- ❌ No semantic tokens

**The important limitation:** the analysis is textual. `lsp/` does not depend on
the compiler crate, so it matches patterns with its own code rather than running
the real lexer and parser. Two consequences follow, and both are worth knowing
before trusting an editor's red squiggle:

1. Diagnostics can disagree with the compiler. A construct the server's patterns
   do not cover is silently not diagnosed, and a type error the compiler reports
   is not something this server can see at all - it never type-checks.
2. A diagnostic the server reports is not proof the program is wrong.

Sharing `astrixa::pipeline` with the compiler is the obvious fix and the reason
this crate is listed as limited rather than complete.

---

## ❌ Known Limitations

### Compiler

1. **No optimization flags** — constant folding, dead-code elimination and small
   function inlining all run on every compile (`src/opt/`), and there is no way
   to turn them off. `--release` on the CLI currently makes no difference for the
   same reason.
2. **No custom error recovery** — parsing stops at the first syntax error. The
   type checker does report every error it finds, so the behaviour differs by
   stage.
3. **A function body is required, and a `-> type` return annotation is not
   syntax.** Both used to be accepted silently, and in the same way: a token the
   parser did not expect was skipped rather than reported. `-> int` left the body
   unparsed, so a whole function compiled to `i32.const 0; return`. Both are now
   errors — see the caveats above.

### Runtime

1. **Single-threaded** — No parallel execution
2. **No Real Async** — Sequential execution only (async syntax not yet implemented)
3. **Limited Debugging** — No step debugger, print-based debugging only
4. **No REPL** — Can't interactively test code
5. **The two runtimes are not interchangeable** — `run.js` has no `fs.*` and
   `run_secure.js` has no legacy `print`/`println`, so a program can instantiate
   under one and fail under the other

### Ecosystem

1. **No Package Registry** — Can't publish/download packages
2. **Limited IDE Support** — The VS Code extension compiles and its grammar is
   checked against the compiler by `compiler/tests/vscode_grammar.rs`, but it is
   never launched: no job starts an editor and drives it, so "it compiles" is
   where the evidence stops. It is also not published to the Marketplace, and the
   `async` keyword in `package.json` was advertising a language the compiler
   cannot parse
3. **No Community Packages** — Standard library only
4. **No Formal Verification** — Can't prove code correctness

---

## 🔮 What is next

Ordered by dependency rather than by calendar quarter; the reasoning is in
[`ROADMAP.md`](ROADMAP.md), under *Ordered by dependency, not by version*.

1. **Make the language usable for real programs** — objects and field access is
   the blocker. No `a.b`, so `msg.sender` is unreachable and `state` cannot be
   keyed by string. Also: wider integers, string locals as values, freeing array
   memory
2. **Let text cross a function boundary** — needs a representation for text in a
   return value and a parameter. A language decision, not a compiler one
3. **Correct the remaining docs** — this file is one of them
4. **Test depth** — the CLI has no tests, and no coverage measurement is configured
5. **Deploy anything at all** — the Web3 story is decided and the provider is real
   (`ASTRIXA_WEB3_RPC_URL` reaches a node and never falls back), but nothing emits
   EVM bytecode, so there is no contract to deploy and no gas to meter
6. **Async** — only after 1–5, and only if a real workflow needs it

---

## 📋 Checklist: When Is ASTRIXA Ready for X?

### ✅ Ready for Learning
- [x] Core language features
- [x] Example programs that compile
- [x] Documentation, with the caveats above

### ✅ Ready for Prototyping
- [x] Type checking with inference
- [x] WebAssembly compilation and two runtimes
- [x] 29 host builtins
- [x] Deterministic AI operations offline, live ones behind an env var

### ⚠️ NOT Ready for Production
- [ ] No contract language at all, so nothing to deploy
- [ ] Web3 reaches a node, but nothing is ever deployed — no EVM output, no gas
- [ ] No package registry
- [ ] The VS Code extension compiles and its grammar is checked, but has never
      been launched in an editor

### ❌ NOT Ready for Mission-Critical
- [ ] No security audit
- [ ] No formal verification
- [ ] No production support channels
- [ ] APIs may change
- [ ] A configured AI provider is non-deterministic and network-dependent

---

## 🤔 FAQ

**Q: Can I deploy ASTRIXA smart contracts to Ethereum?**
A: No, and there is nothing to deploy — there is no contract language. `contract C { fn f() {} }` compiles, but only because the parser skips the word `contract` and reads `f` as an ordinary top-level function. See the caveat above.

**Q: Do AI operations use a real model?**
A: It depends on the environment, and the runtime tells you which before your program runs. With no `ASTRIXA_AI_API_KEY`, the answers are constants from the runtime process. With one, the same calls go to an OpenAI-compatible endpoint. A configured provider never falls back to the local answers.

**Q: Can I build production web servers in ASTRIXA?**
A: No. The web server is a design sketch in `stdlib/web.ax`, and that file does not parse.

**Q: Why does my `contract` block fail to compile, and why did it used to work?**
A: Contracts are not implemented, so it should fail. It used to succeed by accident: the parser skipped tokens it did not recognise, so the header and braces were walked past and the `fn`s inside were read as ordinary top-level functions. It produced a module that was indistinguishable from a compiled contract, which was worse than an error.

**Q: Why does my `fn` with `-> int` fail to compile?**
A: A return type cannot be written. Parameters can be annotated — `fn add(a: int, b: int)` — but there is no `-> int`. That also used to compile, and produced a function that returned zero for every argument.

**Q: Will my code break when ASTRIXA updates?**
A: Possibly. This is v0.2.0-dev; breaking changes are expected until v1.0.0.

**Q: Is there an ASTRIXA community?**
A: Early. See [GitHub Discussions](https://github.com/Podamekalajagadeesh/astrixa-lang/discussions) and [GitHub Issues](https://github.com/Podamekalajagadeesh/astrixa-lang/issues).

---

## 📞 Report Issues

Found something not working as documented?
- **GitHub Issues**: [Report a bug](https://github.com/Podamekalajagadeesh/astrixa-lang/issues/new?template=bug_report.md)
- **Security Issues**: [Use GitHub Security Advisories](https://github.com/Podamekalajagadeesh/astrixa-lang/security/advisories/new)
- **Questions**: [Start a discussion](https://github.com/Podamekalajagadeesh/astrixa-lang/discussions/new)
