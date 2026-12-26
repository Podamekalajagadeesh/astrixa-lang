# ASTRIXA Status Reference — What Works, What Doesn't

Use this document to understand the current state of each ASTRIXA feature. Last
updated: v0.2.0-dev.

Every claim below was checked against the code. Where a feature is described as
working, a test exercises it and CI runs that test. Where it is described as
missing, there is a reason. `docs/ROADMAP.md:23` has the commands to re-verify
any of it yourself.

---

## M1 specification baseline
- Normative M1 index: [`../spec/README.md`](../spec/README.md) and RFC 0014 (`../rfcs/0014-m1-spec-abi-baseline.md`).
- ABI v0 is a **legacy baseline** (not a correctness guarantee). Inconsistent/approximate/unsupported legacy behavior is labeled in `spec/host-abi-v0.md`.
- String/memory ABI is **non-normative** (`spec/string-memory-abi-draft.md`).
- Builtin/import counts are provisional until automated parity checks derive them from compiler/runtime code.

## 📊 Feature Status Overview

| Feature | Status | Production Ready? | Notes |
|---------|--------|-------------------|-------|
| **Core Language** | ✅ Alpha | ⚠️ Experimental | Functions, variables, control flow, loops, arrays |
| **Type System** | ✅ Working | ⚠️ Alpha | Static typing with inference; records with field access; no generics |
| **WebAssembly** | ✅ Working | ✅ Yes | Full compilation pipeline |
| **Standard Library** | ✅ Partial | ⚠️ Basic only | Compiler registry has 39 entries (provisional until automated parity checks); category counts and support status are in `spec/host-abi-v0.md`. 2 of 11 `.ax` modules parse (`math.ax`, `risk.ax`) |
| **Smart Contracts (Astrixcoin subset)** | 🚧 MVP (compiler+local runner) | ❌ No | Experimental RFC 0013 subset only. `runtime/run_contract.js` executes local methods with JSON state/context; no real 256-bit ABI/storage layout/instruction gas/VM/tx/ledger/consensus/chain. Not a production blockchain VM |
| **Astrixcoin (ETH-like chain)** | 🚧 Planned | ❌ No | Not started; see [ASTRIXCOIN_ROADMAP.md](ASTRIXCOIN_ROADMAP.md) |
| **AI Operations** | ✅ Mock + live provider | ⚠️ Limited | `ai.generate/classify/embed` host builtins; mock when unconfigured, OpenAI-compatible live mode when configured |
| **Web Server Runtime** | 🚧 Not implemented | ❌ No | Design only; `stdlib/web.ax` does not parse |
| **Package Manager** | ⚠️ Local only | ❌ No | `add`/`remove`/`list` work; no registry, version ignored |
| **VS Code Extension** | 🚧 Compiles | ❌ No | ~420 lines; TS compiles in CI; not published and not launched against a real editor |
| **Language Server (LSP)** | ✅ Working | ⚠️ Limited | Hover/completion/diagnostics/symbols/definition; textual + compiler-assisted diagnostics paths exist, protocol-tested (`lsp/tests/protocol.rs`, `lsp/tests/differential.rs`) |

---

## ✅ Core Language Features

### What's Implemented

- **Functions** (`fn name(params) { ... }`). Parameters may be annotated or left
  to inference; the parentheses are optional
- **Variables** (`let x = 10`) and assignment (`x = 2`)
- **Control Flow** — `if`/`else`, `else if` chains, `while`, and `for i in a..b
  { }`. The range is half-open, so `0..4` runs four times. An `else if` is
  parsed as the nested `else { if ... }` form, so it behaves identically to
  writing the nesting out
- **`break` and `continue`** — in any loop, including nested ones. `break` leaves
  the innermost loop only; `continue` in a `for` still advances its variable
- **`match`** — arms of a literal (`1`, `"hi"`, `true`), a name that binds the
  value, or `_`. A literal has to be able to match what is being matched against,
  no pattern may be listed twice, no arm may follow one that matches everything,
  and the arms must cover everything: a `Bool` is covered by writing `true` and
  `false`, and every other type needs `_` (or a name) as the last arm. A `match`
  covering only some of the values used to compile and quietly leave 0 where the
  value should have been. A name bound by an arm is that arm's alone: reading or
  assigning it after the `match` is an error on the line that uses it, naming the
  pattern that bound it — it used to type-check and then fail assembly as
  `local.get $v` for a local nothing declared, and an assignment to one was
  accepted and then dropped without a store
- **Imports without qualification** — after `import "math"`, `add(1, 2)` and
  `math.add(1, 2)` both work, and so does a bare call in any expression, and in
  any statement that holds one: `if add(1, 2) == 3`, `match add(1, 2) { ... }`,
  `-add(1, 2)`, `P { x: add(1, 2) }`, `math.add(add(1, 2), 4)`,
  `p.x = add(1, 2)`, the message of a `panic`, and both bodies of a
  `try`/`catch`. A function the program declares itself wins over an import of
  the same name; a name two modules both export has to be qualified, wherever it
  appears
- **Arrays** — literals `[1, 2, 3]`, reads `a[i]`, writes `a[i] = v`, and passing
  one to a function. Integers only. An array is an address in linear memory and is
  allocated by a bump allocator written in WebAssembly, so no host function is
  involved and every runtime works unchanged. Every access is bounds-checked at
  run time against the length in the array's own header: a negative index, or one
  at or past the end, traps before any memory is read or written
- **Records** — `struct Point { x: int, y: int }`, built with
  `Point { x: 1, y: 2 }`, read with `p.x`, and written with `p.x = 1`. Every field
  is annotated and every field must be given a value. A record is one slot — an
  address — so it is passed to a function and returned from one like any other
  value, and a record may nest by value: `o.inner.n` reads a field of a field
- **Optional statement terminator** — a `;` after a statement is accepted and
  means nothing. Statements are otherwise read by looking for the next keyword or
  `}`, so both spellings of the same program behave identically. The one place a
  newline decides anything is the value of a `return`, which must begin on the
  `return`'s own line or the return is bare (RFC 0011 §1.2)
- **Type annotations** — `fn total(xs: Array, n: Int)` and `let t: Int = 0`. The
  names are `int`, `float`, `bool`, `string`, `array`, in any capitalisation. An
  annotation is the type, and is checked at every use; without one, a parameter
  still has its type inferred from the calls that reach it
- **Operators** — arithmetic (`+ - * / %`), comparison (`== != < <= > >=`), and
  logical (`&& || !`). `&&` and `||` short-circuit, so `n != 0 && 100 / n > 1`
  does not divide by zero
- **Comments** (single-line `//`, multi-line `/* */`)
- **Booleans and `if`/`while` conditions** — the result of a comparison. An
  `Int` is accepted as a condition as well as a `Bool` (the `for` desugar is a
  `while` over an integer), and 0 is false and everything else is true. The
  two are interchangeable *only* here: `let b: bool = 1`, `b + 1` and
  `true == 1` are all errors
- **Early `return`** from any function, with or without a value. A bare
  `return` leaves the function carrying nothing; against a declared non-void
  return type it is an error (`'f' is declared to return Int but returns Void`),
  because a caller must never be handed the fabricated `0` a body gets when it
  falls off its end. In an unannotated function it is the same kind of answer a
  `return` of a void call always was: a function that mixes bare returns with
  valued ones is rejected as inconsistent, exactly as one mixing a void-valued
  return with a valued one has always been. A function with a declared non-void
  return type has to be able to reach a return on every path: an `if` needs an
  `else` that also returns, a loop does not count as returning because it may
  run zero times, and neither arm of a `try`/`catch` counts, because control
  transfer out of a `try` body is not implemented. An unannotated function is
  exempt — its return type is inferred from the `return` statements it has, and
  a procedure that returns from one branch and nowhere else still compiles
- **`panic("message")`** — aborts with a message
- **`import`** — resolves a module and inlines its functions; see the caveat
  below

### What's NOT Implemented

- ❌ `&&` and `||` do not return the operands as some languages do; both produce
  0 or 1
- ❌ No labelled `break`/`continue` — there is no way to leave two loops at
  once
- ❌ Arrays do not nest: `[[1]]` is rejected. An array holds integers *or* text
  (RFC 0010), so an element is one slot-wide — two pointers wide is not a type
  this language can write. A literal that mixes the two, `[1, "two"]`, is also
  rejected, and names both types rather than the first one
- ❌ A parameter with no annotation is typed by its callers, so its type depends on
  where it is called from. An annotation removes the guesswork; a default for
  unannotated parameters does not

- ❌ No 64- or 256-bit integers. `u64` and `u256` are unknown type names, and an
  address is not a type
- ❌ No objects, in the sense of a method-bearing value. A **record** is a value
  grouped under a name — `struct Point { x: int, y: int }` — and `p.x` reads a
  field, `p.x = 1` writes one, and a record may nest by value. A record has no
  methods, so there is still no way to write `msg.sender` or a `state` map keyed
  by string; those need a contract language, not a field
- ❌ The array allocator never frees. Memory is handed out and not returned, so
  allocating in a loop grows the heap until it runs out. It does call
  `memory.grow`, so it will not silently corrupt anything first
- ❌ `let x: i64 = 5` and `u64`/`u256` — `i64` is an unknown type name. The names
  that exist are `int`, `float`, `bool`, `string`, `array`
- ✅ `len` on a string, literal or host-returned. Both are one pointer to
  NUL-terminated bytes, and `len` scans to the terminator. It was a compile error on
  a literal until RFC 0009, because a literal was a `(ptr, len)` pair and `len`
  takes one pointer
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
- ❌ `try`/`catch`. The syntax still parses, but the compiler now **rejects** the
  construct — *"try/catch cannot be used: control transfer into `catch` is
  unimplemented"*, with a `help` line pointing at RFC 0011 §4.3 and the error on
  the `try` itself — so no program reaches lowering with one and no reader can
  write it believing the handler will run. The rejection is the RFC's decision
  rather than the feature: a real implementation needs an exception-handling
  proposal, or panics lowered to a status code and tail-dispatched in the caller.
  The audit of what every control-flow construct does today, and the options for
  this one, are in `rfcs/0011-control-flow-semantics.md` (Accepted — decisions
  recorded; §1.2's `return` newline rule, §4.3's rejection, and §5.1's ABI change
  putting `exit` in the `CORE` host set have all shipped, the last one
  accompanied by the §1.3 test pinning that `exit` does not satisfy the
  all-paths return rule)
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

A struct declared in an imported module is reachable too, under the qualified
spelling `module.Struct` in a parameter, a `let` annotation, a return type, and
a record literal — and also under the bare `Struct` when no local record and no
second module claim that name, with a local declaration shadowing the imported
one and a name two modules both declare refused as an ambiguity rather than
guessed. The module's own source uses the bare name for the record it declares,
and the loader rewrites it — a signature, an annotation, and a record literal
inside a body all reach the checker as `module.Struct`, so a module that writes
bare `Point` throughout its own file compiles.

**Text crosses a module boundary now.** A function returns one `i32` and a
parameter is one slot, and RFC 0009 made a string one `i32` rather than a
`(ptr, len)` pair, so a module function can take and return text. Every function in
`stdlib/math.ax` and `stdlib/risk.ax` is still integer-valued, because they were
written before that and nothing has rewritten them — the capability arrived, the
use of it did not. The other
`stdlib/*.ax` files are interface sketches written in syntax the language does not
have, and each is blocked on a *different* thing: `export type X { }` in four of
them, `fn Name::new()` with no associated functions in two, `-> (string, string)`
with no tuples in one, and a `?:`-style operator in one. None of them is blocked
on the return annotation any more — RFC 0008 added `-> type` — which is worth
recording because for several revisions "9 of 11 stdlib files do not parse" was
quoted here as a limitation of the *module system*, and it was one missing grammar
production wearing the wrong label.

**A string is one value.** `let greeting = "hello"` works, `fn f(m: string)` can be
called with a literal, and `fn f() -> string` can return one. Text is a pointer to
NUL-terminated bytes: a literal is stored terminated in the data section, and a host
builtin returns a pointer to a terminated buffer, so there is one representation
rather than two.

This used not to be true, and the failure was worse than a missing feature. A literal
was compiled to a `(ptr, len)` pair, a variable holds one slot, and `local.set` stored
the *length* and left the *pointer* on the operand stack for the next string operation
to pick up:

```astrixa
let a = "one"
let b = "two"
println(a)      // printed "two"
```

The compiler reported success and the module was valid. It read correctly whenever
nothing else had been pushed in between, so `let a = "one"` followed straight by
`println(a)` was right and only a second binding changed the answer. The same cause
produced **six** programs that compiled, were reported as a success, and emitted a
module that fails WebAssembly validation — a `string` parameter, a `-> string` return
fed to `println`, to `keccak`, to `panic`, compared with `==`, and stored in a
variable. `compiler/tests/string_locals.rs` covers all of them, by running the
programs rather than by checking that they assemble, because the bug produced valid
modules.

Two things are still refused, and neither is an accident:

- ❌ **`+` on text.** `let s = "a" + "b"` is a compile error. Concatenation needs an
  allocation and a copy, and there is no string header to allocate into yet.
- ❌ **An array literal that mixes types.** `[1, "two"]` is reported where it is
  written: an array holds one element type, and that type is `Int` or `String`.
  Text in a field and text in an array element are both implemented — RFC 0010 —
  and an array whose elements nothing has pinned (an empty literal) cannot be
  indexed, because guessing which import to print it through is how a program
  prints the wrong thing from a module that validated.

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
defined) and `msg.sender` is a name error (there is no `msg`). `a.b` is a field
read when `a` is a record and a module call when it is a module, so it is a
syntax error only when neither is in scope. The five examples that want these are
quarantined in [`examples/wip/`](../examples/wip/README.md), each with the
specific thing it is waiting on, and `KNOWN_UNCOMPILABLE_EXAMPLES` in
`compiler/tests/wat_validity.rs` fails if that list goes stale in either
direction.

**A return type annotation used not to exist, and used to be dangerous.** The
parser found `->` where the body should start, produced an empty body, and
skipped the rest as unrecognised tokens, so every such function compiled to
`i32.const 0; return` — twelve of them in `examples/math-package`, all returning
zero. RFC 0008 added the syntax: `fn add(a: int, b: int) -> int { return a + b }`
compiles, the annotation is checked against every `return` in the body, and a
body that never returns, or returns the wrong type, is an error. It is no longer
a limitation, and this file used to say otherwise for several revisions after it
stopped being true.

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
- **Core types**: `Int`, `Bool`, `String`, `Array`, `Float`, `Record(name)`,
  `Void`. `String` is one pointer to NUL-terminated bytes — there is no separate
  host-string type, since RFC 0009
- **Records** — `struct Point { x: int, y: int }`, `Point { x: 3, y: 4 }`, `p.x`
  and `p.x = 10`. See `rfcs/0004-records-and-field-access.md`
- **Collections**: arrays of integers

There is no split any more. `String` and `HostString` were two types — a literal was
a `(ptr, len)` pair and a host function returned one pointer — and lowering picked a
different `print` import for each, so getting it wrong printed an address instead of
the text. RFC 0009 made a literal NUL-terminated, so both are one pointer and there is
one `print` import. The `print_host_import` function in `lowering.rs` is now a
two-way choice rather than a three-way one, and `Type::is_text` has one case.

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
- ❌ String-keyed maps. Text can now be *stored* in a field or an array element
  (RFC 0010), which is what a map's values needed; a map itself — lookup by key —
  is unbuilt
- ❌ Arrays of records. An array holds integers or text, so `[P { x: 1 }][0].x`
  is refused with the element type it found, rather than reading a field of an
  integer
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

**What the guarantee does not cover:** bounds are a run-time question, not a type
one — the checker accepts `a[i]` for any `i` and never compares it with `len(a)`.
The access itself is checked when it happens: a negative index, or one at or past
the end, traps before any memory is read or written.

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
- **Deterministic Execution** — same input, same output, *except* where the
  program asks for something the host cannot repeat: `rand` is
  `Math.random` and `time` is `Date.now`, in both `runtime/run.js` and
  `runtime/run_secure.js`, and a configured AI provider is a network call. Every
  other builtin is a pure function of its arguments and of the module's own
  memory, which is why the examples that assert on a transcript avoid `rand` and
  `time`. This line used to name only the AI case, and so read as though
  `rand(10)` were reproducible.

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

Each returns a **host string**: one pointer to a NUL-terminated buffer. That used
to be a *different* representation from a literal, which is why the compiler asked
the host for a length before comparing a verdict against a literal and why `print`
picked a different import for each. RFC 0009 made a literal NUL-terminated too, so
there is one text type and one `print` import.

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
- **`web3.verify` is refused at compile time, for a different reason than it was.**
  It used to be refused because a message and a signature were two different
  representations and no single import signature accepted both — RFC 0009 removed
  that objection, and the call is *still* refused. Verifying a signature is
  secp256k1 `ecrecover`, which JSON-RPC does not expose, so there is nothing to
  call. It is called out because the secure runtime's version returned 1 for every
  input, and the only reason that looked harmless is that the call never assembled.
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

## 🚧 Smart Contracts (Astrixcoin subset) — compiler MVP

Implemented (compiler/language MVP, no chain/node/VM):
- `contract` declarations with `state`, `event`, and methods.
- Types: `Address`, `u256`, `u64`, `bytes32` (MVP; current backend stores values as i32 slots). `bytes` is still not implemented.
- Context in methods: `msg.sender`, `msg.value`, `tx.origin`, `tx.gas_price`, `block.number`, `block.timestamp`, `block.coinbase`.
- `require(cond, msg)`, `revert(msg)`, `emit(Event { ... })` (emit is a runtime hook / ABI metadata; no on-chain log system).
- Determinism guard: nondeterministic/host I/O builtins rejected in contract methods.
- Compiler emits `.wat` and `.abi.json` for contracts.

Not implemented (still required for real Astrixcoin contracts/chain):
- true 256-bit arithmetic/overflow semantics and real address/bytes32 encoding
- mappings/string-keyed state, persistent storage layout/state transition engine
- call/tx ABI encoding/decoding, event log encoding, gas metering, deterministic VM/runtime
- deployment/calls, accounts/ledger/consensus/P2P/RPC (chain is separate)

Examples: `examples/astrixcoin_counter.ax`, `examples/astrixcoin_token.ax`.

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
- ✅ A lockfile is written, and dependencies are checksummed with SHA-256

**Not shipped:**
- ❌ No registry, so `--version` is recorded and ignored — there is nothing to
  resolve it against. `add` searches `./stdlib`, the project's own `modules/`,
  and `/usr/local/lib/astrixa/modules`, and creates a skeleton when it finds
  none, which is why the command warns "Package not found locally" and carries on.
- ❌ No version constraints or conflict resolution
- ❌ `import` itself works — it is not "parsed and dropped", and
  `compiler/tests/imports.rs` drives 44 cases through the real loader — but
  `add` places a module in `modules/`, and `modules/` is not one of the
  directories the loader searches: the source file's own directory, its
  `stdlib/`, `.`, and `./stdlib`. A package added that way is therefore not yet
  visible to an `import` of its name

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

**The important limitation:** diagnostics come from the real compiler — `lsp/`
depends on the `astrixa` crate and runs `astrixa::pipeline::compile_to_wat`, so
what an editor underlines is what `astrixa check` would say, and
`lsp/tests/differential.rs` drives the same corpus through both and fails if they
ever disagree. What remains textual is everything else: hover, completion,
document symbols and go-to-definition are the server's own pattern matching over
the open buffer, not the compiler's AST. Two consequences follow, and both are
worth knowing before trusting an editor's outline:

1. Hover, completion and go-to-definition can disagree with the compiler. A
   construct the server's patterns do not cover is silently absent, and the
   server still never type-checks — an outline is not evidence a program is
   well-typed, only that it is well-shaped.
2. Diagnostics are the one part of this server that *is* proof: they come from
   the same pipeline the command line runs.

The parser has no error recovery, so a syntax error yields one diagnostic and
nothing after it. That is the compiler's behaviour and the server inherits it
rather than fixing it.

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
3. **A function body is required.** It used to be accepted silently: a token the
   parser did not expect was skipped rather than reported, so a function with no
   body compiled to `i32.const 0; return`. That is an error now. A `-> type`
   return annotation *is* syntax — RFC 0008 added it, and it is checked — so it
   is not a limitation any more, though this line said so for several revisions
   after it stopped being true.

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

1. **Make the language usable for real programs** — records and field access are
   done (RFC 0004), so the remaining blockers are the ones a record does not
   supply: ambient values such as `msg` and `tx`, a string-keyed `state` map, a
   `contract` declaration form, wider integers, and freeing array and record
   memory
2. **Use the text representation that now exists** — RFC 0009 landed: a string is
   one pointer, literals are stored NUL-terminated, and the six programs that
   emitted unloadable modules are fixed. RFC 0010 then put that pointer where a
   value goes — in a record field and in an array element — so what is left of
   this item is `+` on text, which needs an allocation to concatenate into and is
   not a representation problem any more. `array<string>` is the annotation with
   no syntax: a field of type `array` is an array of integers, and a text array is
   written without one
3. **Correct the remaining docs** — this file is one of them
4. **Test depth** — the CLI has 26 tests, all of them argument parsing and
   template selection in `astrixa-cli/src`; nothing in Rust drives `build` or
   `run`, so the end-to-end path is covered only by a shell step in CI, and no
   coverage measurement is configured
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
A: No, and there is nothing to deploy — there is no contract language. `contract C { fn f() {} }` does not compile: the parser refuses `'contract'` as something that cannot start a declaration and says the contract language is absent. It used to succeed by accident — the word and the braces were skipped and `f` read as an ordinary top-level function — which was worse than an error, because the module that came out was indistinguishable from a compiled contract. See the caveat above.

**Q: Do AI operations use a real model?**
A: It depends on the environment, and the runtime tells you which before your program runs. With no `ASTRIXA_AI_API_KEY`, the answers are constants from the runtime process. With one, the same calls go to an OpenAI-compatible endpoint. A configured provider never falls back to the local answers.

**Q: Can I build production web servers in ASTRIXA?**
A: No. The web server is a design sketch in `stdlib/web.ax`, and that file does not parse.

**Q: Why does my `contract` block fail to compile, and why did it used to work?**
A: Contracts are not implemented, so it should fail. It used to succeed by accident: the parser skipped tokens it did not recognise, so the header and braces were walked past and the `fn`s inside were read as ordinary top-level functions. It produced a module that was indistinguishable from a compiled contract, which was worse than an error.

**Q: Why does my `fn` with `-> int` fail to compile?**
A: It can. `fn add(a: int, b: int) -> int { return a + b }` compiles, and the annotation is checked — a body that returns a string, or that never returns at all, is a type error. This FAQ said otherwise for several revisions after it stopped being true; RFC 0008 added the syntax and the text was not updated, which is the same failure as a stale status line and took the same kind of probe to find.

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
