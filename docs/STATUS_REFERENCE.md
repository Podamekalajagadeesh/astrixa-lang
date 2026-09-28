# ASTRIXA Status Reference — What Works, What Doesn't

Use this document to understand the current state of each ASTRIXA feature. Last updated: v0.1.0 Alpha (January 2026).

---

## 📊 Feature Status Overview

| Feature | Status | Production Ready? | Notes |
|---------|--------|-------------------|-------|
| **Core Language** | ✅ Working | ⚠️ Experimental | Functions, variables, control flow |
| **Type System** | ✅ Complete | ✅ Yes | Static typing with inference |
| **WebAssembly** | ✅ Working | ✅ Yes | Full compilation pipeline |
| **Standard Library** | ✅ Partial | ⚠️ Basic only | AI, Web3, crypto, JSON modules |
| **Smart Contracts** | ✅ Proof-of-Concept | ❌ No | Basic functionality, not audited |
| **AI Operations** | ✅ Mock/Deterministic | ⚠️ Limited | No real LLM integration yet |
| **Web Server Runtime** | 🚧 In Development | ❌ No | Framework designed, not implemented |
| **Package Manager** | ⚠️ Local only | ❌ No | `add`/`remove`/`list` work; no registry |
| **VS Code Extension** | ✅ Basic | ✅ Yes | Syntax highlighting, basic LSP |
| **Language Server (LSP)** | ✅ Working | ⚠️ Limited | Hover, completion, diagnostics, symbols, go-to-definition |

---

## ✅ Core Language Features

### What's Implemented

- **Functions** (`fn name(params) { ... }`), with untyped parameters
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
- **`import`** — a bare module name is parsed and ignored; see the caveat below

### What's NOT Implemented

- ❌ Type annotations on locals or parameters (`let x: i64 = 5` is a syntax error).
  Types are inferred; there is nowhere to write one.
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
- ❌ Array literals — `[1, 2, 3]` is a syntax error
- ❌ Functions as values. `twice(inc, 5)` is now **rejected at compile time** with
  a message saying so. It used to pass the type check and then produce a module
  that failed WebAssembly validation, because the checker has no function type to
  compare a callee against and lowering emitted a call to a function nobody had
  declared.
- ❌ Async/await (RFC approved, not implemented)
- ❌ Closures with captured state
- ❌ Higher-order type system (generics, traits)
- ❌ Pattern matching, though `match` parses
- ❌ Exception handling (`try`/`catch`)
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
have — typed parameters, `U256`, `map<K,V>`, `contract` — so they do not parse
and cannot be imported yet.

**String locals are not general-purpose values.** A string literal is compiled to
a `(ptr, len)` pair of `i32`, but a local holds one slot, so the pair does not
survive being stored. A string can be passed in an argument position or compared
against a literal; binding one with `let` and using it later does not work. The
shipped example compares the classifier's verdict inline for this reason.

### Limitations

- **No recursion limit checks** — Deep recursion can overflow the stack
- **No tail-call optimization** — Tail-recursive functions won't be optimized
- **Single-threaded** — No concurrent execution
- **Limited memory management** — WASM linear memory only

---

## ✅ Type System

### What's Complete

- **Static Type Checking** — All type errors caught at compile time
- **Type Inference** — Automatic type detection from literals
- **Core Types**: `Int`, `String`, `Bool`, `Float`, `Void`
- **Web3 Types**: `Address`, `U256` (for blockchain contexts)
- **Collections**: Basic arrays

### What's NOT Implemented

- ❌ Generic types (`Array<T>`, `Map<K, V>`)
- ❌ Union types (`Type1 | Type2`)
- ❌ Nullable types
- ❌ Struct/record types
- ❌ Enum types
- ❌ Type classes/traits

### Type Safety Guarantees

```astrixa
let x = 10
x = "hello"    // ❌ Compile error — guaranteed!
```

**Guarantee:** If code compiles, all type operations are safe.

---

## ✅ WebAssembly Support

### What's Implemented

- **Full Compilation Pipeline**: `.ax` → Bytecode → WebAssembly
- **Execution Targets**:
  - Node.js runtimes (`runtime/run.js`, `runtime/run_secure.js`)
  - Browser, via the playground in `playground/` — the compiler runs in the page
    as WebAssembly and nothing is uploaded
  - Embedded systems (any WASM runtime)
- **Memory Model**: Linear memory (4GB addressable)
- **Deterministic Execution** — Same input always produces same output

### Performance

- **Typical Compile Time**: 500ms - 2s (depending on code size)
- **Generated WASM Size**: 10KB - 100KB (including runtime)
- **Execution Speed**: Near-native performance (WASM JIT capable)

### Limitations

- **No Streaming/SIMD** in current version
- **Single Linear Memory** — No segmented memory
- **No Direct DOM Access** — From browser WASM

---

## ✅ Standard Library

### AI Module (`ai`)

**Implemented:**
- `ai.classify(text: String) -> String` — Classification, answered with one label from `ASTRIXA_AI_CLASSIFY_LABELS`
- `ai.sentiment(text: String) -> String` — Alias for classify
- `ai.tokenize(text: String) -> Array` — Split text into tokens
- `ai.generate(prompt: String) -> String` — Generate text
- `ai.model(name: String) -> Model` — Load model (mock)
- `ai.infer(model, text) -> Result` — Run inference
- `ai.embed(text: String) -> String` — Embedding, as bracketed vector text

**Provider:**
- ✅ OpenAI-compatible endpoints (`ASTRIXA_AI_API_KEY` + `ASTRIXA_AI_BASE_URL`)
- ✅ Local constants when no key is set, so the compiler and runtime stay usable offline
- ✅ The runtime reports which one answered, before the program runs
- ✅ A configured provider that fails raises an error; it never falls back to local answers
- ✅ A classifier answer outside the configured labels raises an error
- ✅ `run_secure.js` requires the `net.http` capability (`ASTRIXA_ALLOW_NETWORK=1`) for a live call

**NOT Implemented:**
- ❌ Anthropic Claude as a first-class provider (an OpenAI-compatible gateway works)
- ❌ Fine-tuning
- ❌ Vector database integration
- ❌ Streaming responses
- ❌ Per-call `ai.model` / `ai.infer` selection (the model comes from the environment)

**Important:** With no key set, AI operations are **deterministic** — they
return constants from the runtime process, so the same input always produces the
same output. Setting `ASTRIXA_AI_API_KEY` makes the same calls non-deterministic
and network-dependent; the runtime banner is what tells the two apart in a
transcript.

### Web3 Module (`web3`)

**Implemented:**
- `chain.id` — Current chain ID (Ethereum mainnet = 1)
- `chain.name` — Chain name
- `msg.sender` — Transaction sender address
- `msg.value` — ETH value sent
- `msg.data` — Transaction data
- `tx.hash` — Transaction hash
- `tx.timestamp` — Block timestamp

**NOT Implemented:**
- ❌ Contract deployment
- ❌ Contract interaction (calling other contracts)
- ❌ Events/logs
- ❌ Storage persistence across blocks
- ❌ Mainnet connection (mock/test only)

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
- ❌ Real Keccak-256, or any Ethereum-compatible hash
- ❌ Signing/signature verification (`web3.sign` and `web3.verify` are mocks)
- ❌ Encryption/decryption
- ❌ Key management

### Other Modules

- `io.print()` — ✅ Working (console output)
- `io.read()` — ❌ Not implemented
- `json.parse()` — ✅ Basic implementation
- `json.stringify()` — ✅ Basic implementation
- `fs.*` — ❌ Not implemented (no file system in WASM)
- `net.*` — ❌ Not implemented (no direct network access)

---

## ⚠️ Smart Contracts

### Current State: Proof-of-Concept

ASTRIXA can **compile smart contract syntax**, but deployment and execution on real blockchains is **not supported**.

**What works:**
- ✅ Contract declaration syntax
- ✅ State variables (simple)
- ✅ Function definitions
- ✅ Basic logic

**What doesn't work:**
- ❌ Deploying to Ethereum/L2s
- ❌ Storage persistence
- ❌ Contract interaction (calling other contracts)
- ❌ Security audit-ready code
- ❌ Gas optimization

### Example (Works, but won't deploy)

```astrixa
contract SimpleTransfer {
  state balance: u256
  
  fn transfer(to: address, amount: u256) {
    balance = balance - amount
    print("Transferred!")
  }
}
```

This compiles to WebAssembly, but:
1. It won't persist state between calls
2. It can't interact with real blockchain
3. It's not audited for security

**Current Use:** Testing contract logic locally, prototyping DeFi ideas, learning smart contract programming.

---

## 🚧 In Development

### Web Server Runtime

**Status:** Framework designed, implementation pending

**Planned syntax:**
```astrixa
use std::web

server {
    route GET "/" {
        return json({ message: "Hello" })
    }
    
    route POST "/api/data" {
        let body = request.body()
        return json({ received: body })
    }
}

server.listen(8080)
```

**ETA:** v0.2.0 (Q2 2026)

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

**Status:** OpenAI-compatible provider shipped; everything else pending

**Shipped:**
- ✅ OpenAI-compatible provider for `ai.generate`, `ai.classify` and `ai.embed`
- ✅ Tested against a local stub, so the live path is covered without an API key

**Planned:**
- ❌ Anthropic Claude as a native provider
- ❌ Local LLM support (Ollama, llama.cpp) without a gateway
- ❌ Streaming responses
- ❌ Fine-tuning API

**Known limitation:** WebAssembly imports are synchronous and Node has no
synchronous HTTP client, so a live call is made by `curl` in a subprocess and
waited on. That is a process per call, and it is why a live provider is opt-in
behind an environment variable rather than a default. `Atomics.wait` would block
the main thread and is rejected by Node, so a worker-thread runtime would be
needed to remove it.

**ETA:** v0.3.0+ (Q3+ 2026)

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
3. **No import resolution** — `import` is parsed and then dropped, so a module
   system is a design rather than a feature. See the caveat above.

### Runtime

1. **Single-threaded** — No parallel execution
2. **No Real Async** — Sequential execution only (async syntax not yet implemented)
3. **Limited Debugging** — No step debugger, print-based debugging only
4. **No REPL** — Can't interactively test code

### Ecosystem

1. **No Package Registry** — Can't publish/download packages
2. **Limited IDE Support** — Basic syntax highlighting only
3. **No Community Packages** — Standard library only
4. **No Formal Verification** — Can't prove code correctness

---

## 🔮 Future Roadmap

### v0.2.0 (Q2 2026)
- [ ] Async/await support
- [ ] Web server framework
- [ ] Package manager v1
- [ ] Better error messages

### v0.3.0 (Q3 2026)
- [ ] Real LLM API integration
- [ ] Advanced type features (generics, traits)
- [ ] Formal verification support
- [ ] IDE plugins (VS Code, Neovim, etc.)

### v1.0.0 (2026)
- [ ] Production-ready smart contracts
- [ ] Full standard library
- [ ] Community package ecosystem
- [ ] Security audit for smart contract use

---

## 📋 Checklist: When Is ASTRIXA Ready for X?

### ✅ Ready for Learning
- [x] Core language features complete
- [x] Clear documentation
- [x] Example programs
- [x] IDE support

### ✅ Ready for Prototyping
- [x] Type system complete
- [x] WebAssembly working
- [x] Basic standard library
- [x] Deterministic AI operations

### ⚠️ NOT Ready for Production
- [ ] Smart contracts not audited
- [ ] Package manager not built
- [ ] Web server runtime not ready
- [ ] Real LLM integration missing

### ❌ NOT Ready for Mission-Critical
- [ ] No security audit
- [ ] No formal verification
- [ ] No production support channels
- [ ] APIs may change

---

## 🤔 FAQ

**Q: Can I deploy ASTRIXA smart contracts to Ethereum?**  
A: Not yet. Current contracts are proof-of-concept. Target: v1.0.0.

**Q: Do AI operations use real machine learning?**  
A: No. Current AI is deterministic mock using heuristics. Real LLM integration planned for v0.3.0+.

**Q: Can I build production web servers in ASTRIXA?**  
A: Not yet. Web framework is in development. Target: v0.2.0.

**Q: Will my code break when ASTRIXA updates?**  
A: Possibly. Current version is v0.1.0 alpha — breaking changes expected until v1.0.0.

**Q: Is there an ASTRIXA community?**  
A: Growing! Check [GitHub Discussions](https://github.com/Podamekalajagadeesh/astrixa-lang/discussions) and [GitHub Issues](https://github.com/Podamekalajagadeesh/astrixa-lang/issues).

---

## 📞 Report Issues

Found something not working as documented?
- **GitHub Issues**: [Report a bug](https://github.com/Podamekalajagadeesh/astrixa-lang/issues/new?template=bug_report.md)
- **Security Issues**: [Use GitHub Security Advisories](https://github.com/Podamekalajagadeesh/astrixa-lang/security/advisories/new)
- **Questions**: [Start a discussion](https://github.com/Podamekalajagadeesh/astrixa-lang/discussions/new)
