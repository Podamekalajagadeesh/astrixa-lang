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
cargo test  --manifest-path astrixa-cli/Cargo.toml
cargo clippy --manifest-path astrixa-cli/Cargo.toml --all-targets -- -D warnings

# Do the two JavaScript hosts still agree with the compiler about the heap?
./scripts/test_host_alloc.sh
```

A feature counts as working when all three hold: a test covers it, CI runs that
test, and the test asserts on behaviour rather than on a substring.

---

## Current status

**Version:** 0.2.0-dev (pre-release)
**Tests:** 892 compiler (837 integration in `compiler/tests/`, 55 unit in
`compiler/src/`), 16 language server (11 differential against the compiler, 5
protocol), 26 CLI — every figure checked by
`compiler/tests/docs_claims.rs`
**CI:** 6 jobs — compiler, language server, CLI, runtime, VS Code extension,
playground — all gating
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

Implemented: functions, `let`, assignment, `if`/`else`, `while`, `for i in a..b`
(half-open), `for value in array` over integer/text arrays, `break`/`continue`,
`+ - * / %` (including `String + String`),
`== != < <= > >=`, short-circuiting `&& || !`, `//` and `/* */` comments,
optional `;`, `print`, `println`, `panic`, and comparisons in conditions.

Also: `struct` declarations with `Name { field: value }` construction and `p.x`
reads and writes (RFC 0004). A record is a block of one `i32` per field, a value
is its address, and it shares the array allocator — so no runtime changed. It
has **reference** semantics (`let q = p` aliases, and a write through `q` shows
up through `p`), its fields are all annotated and all named at construction, and
two records with the same fields are different types. A field may hold text and
an array may hold text — one pointer each, RFC 0010 — but an array cannot hold
records, and a field declared `array` is an array of integers: there is no
`array<string>` to write yet.

Types are inferred, and may also be written: `fn f(n: int)`, `fn f(p: Point)` and
`let t: int = 0`. The names that exist are `int`, `float`, `bool`, `string`,
`array`, and any declared record, in any capitalisation. `let x: i64 = 5` is a
type error, and says so at the type checker rather than the parser.

### Standard library

Callable, with host implementations in `runtime/run.js` and `runtime/run_secure.js`:

- **Core** — `print`, `println`, `panic`, `exit`, `input`, and `len`
- **Math** — `abs`, `pow`, `sqrt`, `min`, `max`, `rand`
- **Time** — `time`, `sleep`
- **Crypto** — `hash`, `sha256`, `keccak`
- **AI** — `ai.generate`, `ai.embed`, `ai.classify`
- **Web3** — `web3.wallet`, `web3.sign`, `web3.keccak`, `web3.balance`,
  `web3.send`. All of them reach a JSON-RPC node when `ASTRIXA_WEB3_RPC_URL` is
  set, and are named as local constants when it is not; the runtime prints which
  before the program runs and a configured provider never falls back.
  `web3.verify` is a compile error — see item 5
- **Filesystem** — `fs.read`, `fs.write`, `fs.delete` (capability-gated)

Four notes, because the names mislead:

- **`len` means two different things.** On text it counts bytes to the NUL
  terminator, so `len("abc")` is `3` — which was a compile error until RFC 0009
  made a literal one pointer. On an array it reads the length word instead, so
  `len([1, 2, 3])` is `3` too. One name, and the compiler picks between a host
  import and an `i32.load` by asking what it was given.
- **`keccak` is not Keccak-256.** It returns SHA-256 and the runtime prints
  "using SHA256 approximation" when it does. Ethereum compatibility is not
  there. `sha256` is genuine.
- **The bare `web3.*` are local; with an endpoint they are not.** They used to be
  constants in the runtime process, so a transcript could not be read to tell a
  chain's answer from a fake one. `ASTRIXA_WEB3_RPC_URL` now makes them real
  JSON-RPC, the runtime prints which mode is running, and a configured provider
  never falls back. A balance is still truncated to 32 bits, and the runtime says
  so when it does. `web3.verify` cannot be called at all.

Crypto functions are called **bare** — `sha256("x")`. The `crypto.sha256(...)`
form that appeared in older documentation is not a valid call and is now a
compile error.

- **`import ai` makes a call un-callable.** An unrelated arity bug, found while
  checking which bare names the editor should highlight. With `import ai`, both
  `ai.generate("x")` and the bare `generate("x")` fail with the same message:

  ```
  TypeError: 'ai.classify' expects 1 argument, got 2
  ```

  One argument was passed, and `generate` is not `classify`, so the message names
  the wrong function *and* miscounts. The arity check is looking up the wrong
  entry in the module's function table. `ai.generate` is the one that works —
  which is why `test_step47_stdlib.ax` runs and this does not, and why the
  flagship example is unaffected. Recorded rather than fixed here: it is in the
  import path, not in the operators or the grammar, and mixing the two would
  make a passing test suite mean less.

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
  `templates`, `init`, `check`, `clean`. Tested: 26 tests over the argument
  parser, `astrixa.toml` loading, and the project templates. Every template is
  compiled by the test suite, which is how two of the four were found to generate
  projects that do not build
- **Language server** — hover, completion, diagnostics, document symbols,
  go-to-definition. Its analysis is textual: `lsp/` has no dependency on the
  compiler crate, so it never type-checks. `lsp/tests/differential.rs` now runs
  both over the `tests/` corpus and fails on a disagreement in either direction,
  which is what "can disagree in both directions" was previously only a sentence
  about. The root cause is on the compiler side — see item 7
- **VS Code extension** — a real LSP client plus a TextMate grammar, ~420 lines.
  **It did not compile**, and is now built in CI. It was written against the
  `vscode-languageclient` 7.x API while the dependency sat at `^8.1.0`, where
  `onReady()` was removed and `start()` returns a promise rather than a
  disposable — three `tsc` errors, and nothing to report them. The grammar also
  highlighted eight functions and five keywords the language does not have;
  `compiler/tests/vscode_grammar.rs` now checks every word it highlights against
  the lexer's keywords and the stdlib registry, in both directions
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
| Smart contracts | `rfcs/0003-smart-contract-subset.md` | not built at all. `contract` is not a keyword, so contract-shaped source *compiles* by being walked past — see `docs/STATUS_REFERENCE.md`. Nothing emits EVM |
| JSON, networking | `stdlib/json.ax`, `stdlib/net.ax` | interface sketches in files nothing parses. Calling them is a compile error |
| Broader stdlib surface | `stdlib/*.ax` | 9 files declaring APIs with no host functions behind them. `web.ax` declares handlers as `handler: fn`, and the language has no function type |
| Package registry | — | `add`/`remove`/`list` work against the local filesystem only. `--version` is recorded and ignored, because there is no registry to resolve it against |
| Control-flow decisions | `rfcs/0011-control-flow-semantics.md` (Accepted) | All four behaviour-changing decisions have shipped: `match`-binding scope as a defect fix (§3.3); the `return` newline rule (§1.2) — a `return` takes a value only when its first token is on the `return`'s own line, tested by the 18 tests in `compiler/tests/bare_return_newline.rs` — and rejecting `try`/`catch` (§4.3) with the diagnostic that names the RFC, tested by the 9 tests in `compiler/tests/try_catch_rejection.rs`; and adding `exit` to the host ABI `CORE` set (§5.1) in one change across the CLI runner, the playground and `compiler/tests/host_abi.rs`, with the host-side `scripts/test_exit_capability.sh` checking the real exit codes on both Node runtimes — including the secure runtime's default denial, which §5.1 part 1 preserves. The §7 *Open* table still holds what the RFC refused to decide, including whether `exit` gains an `unreachable` in codegen now that it is in `CORE` |

**All six files in `examples/` compile.** Five more live in `examples/wip/` and
do not, because of field access, `U256`, `msg.sender`, or a module that does not
exist. Each records what it is waiting on. They are listed in
`KNOWN_UNCOMPILABLE_EXAMPLES` in `compiler/tests/wat_validity.rs`, and that test
fails both when an unlisted example breaks and when a listed one starts compiling
— so the gap is tracked rather than hidden. `main.ax` left the list when `import`
started resolving.

The programs in the top-level `tests/` directory are not orphaned and are not
counted here; `compiler/tests/corpus.rs` compiles all 27, runs the ones with a
`main`, and records the ones it cannot. See item 4.

---

## Not started

No code, no design document. Listed so the gap is explicit.

ENS resolution · multi-chain (Polygon, Arbitrum, Solana, Aptos, Cosmos) · event
listening and logs · EVM bytecode generation · gas metering · native and
contract compilation targets · HTTP server, routing, middleware, CORS · real
Web3 RPC access · a `contract` declaration form · ambient values (`msg`, `tx`) ·
string-keyed maps · 64-bit integers ·
freeing record or array memory · closures and first-class functions · generics,
traits · nullability · sum types · `try`/`catch` · macros · concurrency ·
find-references in the LSP · debugger · profiler · benchmark suite ·
performance regression testing · security audit

`match` is not on this list because it parses and lowers to an if/else chain.
Two things about it are worth recording rather than listing: it cannot take a
block body — `5 => { ... }` is a syntax error — and an arm whose body is text,
`2 => "hi"`, left two values where the result slot stores one, so the module
failed WebAssembly validation. **Both halves are now fixed.** The void-call case
(`2 => println(1)`, which leaves *nothing*) was a store with no operand; the text
case was a `(ptr, len)` pair in a one-slot world, and RFC 0009 made a string one
pointer, so an arm body that is text leaves one value like every other expression.
`compiler/tests/match_arms.rs` asserted the text case was broken and said what to do
when it stopped being: *"if this is now passing, the fix landed and this test should
be replaced with one asserting the module runs."* It was the only test in the
repository that failed because RFC 0009 worked.

`match` had no test coverage at all before this, and a construct that parses, lowers
and is documented can still be wrong.

Objects and field access are no longer on this list: RFC 0004 is implemented.
What it left out is on it — a `contract` declaration, ambient values, and
freeing memory — because a record is the substrate for those and not a
substitute for them. Text in a slot is no longer on this list either: RFC 0010
put a pointer in a field and in an array element.

---

## Ordered by dependency, not by version

The previous roadmap advanced by calendar quarter, which is how work that
depended on other work got marked done anyway. This sequence is ordered by what
unblocks what.

**1. Make the language usable for real programs**
Done so far: range and array-value `for` loops, `break`/`continue`, logical
operators (`&&`, `||`, `!`) that short-circuit, integer/text arrays, type
annotations, an optional statement terminator, imports that can be called without qualifying,
**records and field access** (RFC 0004), and **a unary minus and boolean
comparison** (RFC 0005) — `abs(-42)` and `flag == false` were both rejected, and
between them they were the recorded reason for four of the corpus programs.

An earlier version of this entry called field access *the* blocker and said the
five examples in `examples/wip/` were each blocked on it, on `U256`, or on a
missing module. Having read all five, that was wrong in a way that would
misorder the work. Field access was **necessary but nowhere near sufficient**:
implementing it left all five still uncompilable, and it still does. What they
actually need, each verified against the source rather than the list:

| Example | What is missing |
|---|---|
| `wallet_contract.ax` | a `contract` declaration form, and `msg.sender` |
| `contract_with_ai_advanced.ax` | a `contract` form, a string-keyed `state` map, `emit`, and `ai.model`/`ai.infer` — none of which exist |
| `smart_contract_token.ax` | a `contract` form, a string-keyed `state` map, `U256` |
| `defi_portfolio_demo.ax` | an `ai-tools` module that does not exist |
| `package_usage_example.ax` | `factorial`, `is_even`, `is_odd` in `math` |

So the first remaining blocker is a **`contract` declaration form** — there is no
declaration in the language that groups functions and ambient state, and
`contract` is not a keyword. Records are the other half of that change and are
now done; what is missing on top of them is:

- **`msg` and `tx`.** Ambient values the host supplies. A record type with a
  field read, and nothing supplies one.
- **A string-keyed `state`.** A record field can hold text now (RFC 0010), so the
  keys are no longer the obstacle — what does not exist is a map: lookup by key
  rather than by offset. With one record type and one field read, a map would
  have to be a field named by a string, and the language has no way to say that.
- **`U256`**, which needs 64-bit integers first.
- **Freeing record and array memory.** The allocator has no `free`, so a record
  built in a loop exhausts memory.

`compiler/tests/wat_validity.rs` still names which examples are uncompilable and
fails if the list goes stale.

Both need an RFC: new syntax and a type system change, per
`rfcs/RFC_PROCESS.md`. RFC 0003 already sketches a contract subset, over a
language that does not exist — `state: [...]`, `U256`, `Address`, `require`,
`emit`, `-> bool` — so it should be reconciled with what is actually built rather
than treated as a spec to implement against.

**2. Let text cross a function boundary — implemented (RFC 0009, RFC 0010)**
`import` now resolves, `export` is enforced, an imported function can be called
with or without its module name — as a direct argument or nested inside any
expression: a comparison, a `match`, a record field, an argument of an explicitly
qualified call — and modules compose integer logic;
`stdlib/math.ax` and `stdlib/risk.ax` are real. What stood in the way of a module
being a general library was that a function returned one `i32` while a string
literal was a `(ptr, len)` pair and parameters were all typed as integers, so a
module could do arithmetic and nothing else. Choosing a representation for text in
a return value and a parameter was a language decision rather than a compiler one.

**RFC 0009 made that choice, and it is implemented.** A string is one pointer to
NUL-terminated bytes: a literal is stored terminated in the data section, and a host
builtin returns a pointer to a terminated buffer, so there is one text type and one
`print` import. The reason it was worth writing down is that the gap was not only a
missing feature. `Type::String` was a two-value representation and only a string
literal actually produced two values, so every *other* producer of it — a `-> string`
return, a `string` parameter — supplied one value where the type claimed two. Six
programs compiled, were reported as a success, and emitted a module that failed
WebAssembly validation; a seventh printed the wrong text. A store into a variable
had been closed earlier by refusing it, and RFC 0009 superseded that refusal rather
than sitting beside it.

Sixteen host imports changed arity, in three runtimes. The corpus is the gate: every
one of the 27 programs produces byte-identical output, which is acceptance criterion
6 and the assertion that a representation change did not quietly alter behaviour.

What it did **not** unblock, counted rather than estimated: none of the five examples
in `examples/wip/` and none of the `stdlib/*.ax` sketches, because each is blocked on
a map, an ambient value, a wider integer or a missing grammar production rather than
on a representation. `test_type_system.ax` still fails on its string-to-integer
assignment; its string concatenations now work.

**3. Correct the remaining docs**
Done: `runtime/README.md`, `docs/CLI_REFERENCE.md`, `docs/STATUS_REFERENCE.md`,
`docs/PROJECT_STRUCTURE.md`, `examples/README.md`, the crypto naming,
`GAS_MODEL.md` (marked historical), and the CHANGELOG's claim that the LSP shares
the compiler pipeline — it does not.

The audit list is now empty. `AI_PRIMITIVES.md` was corrected to describe the
three builtins that exist, and `compiler/tests/docs_builtins.rs` now reads **every**
markdown file in the repository and fails on one that shows a call to a function
the language does not have — asking `astrixa::stdlib` rather than keeping a list,
so a new builtin needs no change to the test.

That test found more than the list said. `docs/stdlib/ai.md` documents 26
functions that have never existed, `docs/stdlib/web3.md` an ethers-style API that
is not what was built, `docs/language/async.md` a whole `Promise` model that RFC
0002 still has as a Draft, and `docs/language/errors.md` a `Result` type. Together
1,300 lines of design sketch presented as reference. Each now carries a banner
saying so and pointing at the file that is correct, rather than being rewritten —
the purpose of those files is to record the target, and a reader arriving at one
now learns in the first three lines that it does not compile.

`lsp/LSP_GUIDE.md` was the exception, and it is the interesting one: it showed
`ai.model` and `ai.infer` as the example of what the editor's features are for, and
`tests/ai_test.ax` in the corpus is written that way. A documentation file taught
someone to write a program that cannot compile, and the corpus has been recording
the consequence ever since. Its example now uses a real builtin.

**The three tests that keep documentation honest**, all asking the code rather
than a list: `readme_claims.rs` compiles the README's examples,
`docs_builtins.rs` checks every file's function names, and `corpus.rs` runs the
programs in `tests/`. Each found something the other two could not.

**4. Test depth**
The compiler's 294 and the CLI's 26 cover the pipeline and the toolchain; the
LSP's 5 cover the protocol. Add coverage measurement before making any coverage
claim.

The 27 programs in `tests/` are now **wired in** rather than orphaned.
`compiler/tests/corpus.rs` compiles every one, runs the ones with a `main` through
the real Node runtime, and compares the output against expectations derived by
reading the source. A file not in its table fails the test, so a new program has
to be triaged rather than left for a reader to trip over. 17 run, 2 are
library-shaped with no `main`, and 8 are recorded as uncompilable with the
documented limitation each one hits: two do arithmetic on floats, one writes a
`contract`, one builds an array of strings, one calls `ai.model` and `ai.infer`,
one assigns a string to an integer local, and two call a helper without
parentheses.

`compiler/tests/corpus.rs` also checks those three numbers against the table
above, so this paragraph cannot drift from it again. It drifted twice first,
once when RFC 0005 promoted three programs out of the uncompilable list and
once when the count itself was written down wrong — and the reason it went
wrong twice is that a table and a sentence about a table are two places to
change and nothing checked that both had been.

Writing it has been the single most productive thing done to this repository.
Every round of "make it run, then check the numbers" found a bug that produced a
plausible wrong answer: `len` on an array, a bare function name used as a
statement, two of four templates that did not build, `fn main {` reported as an
error by the editor, and eight functions the grammar highlighted that the
language does not have. None of them needed a bug report to be found, and none
would have been found by a test that only checked that output *changed*.

The expectations are hand-derived, not recorded from a run. That is the whole
value: an expectation captured from the current output passes against a compiler
that is wrong, and one derived by hand is an oracle. `test_step45_while_loops`
is the clearest case — ten loops concatenated, each of which has to be right for
the 32-character string to match.

Writing it found a bug on the day it was written: `fn main { helper }`, naming a
function without calling it, compiled and emitted `local.get` for a local that
does not exist. Two of the 27 hit it.

The CLI had no tests at all, and one of the five gating CI jobs therefore proved
only that the crate compiles. Adding them found three things that were wrong, none
of which a compile check could have caught: two of the four project templates
generated projects that did not build, `astrixa --version` disagreed with its own
crate version, and `len` on an array returned the wrong number. That last one is
in the compiler, and the CLI is where it was found — because a template averages
an array, and the answer was wrong. The first test to run is the one that compiles
every template, which is the cheapest way to keep a project generator honest.

Worth noting alongside this: a module that validates is not a module that is
correct. `wat_validity.rs` ran `wasmparser::Validator` over every example and
passed while both example packages compiled to functions that returned zero for
every argument — a library whose every function was `0` looked exactly like a
working one from the outside. Validity checks were necessary and not
sufficient; the gap is now closed by requiring a body at all, but it is the shape
of the blind spot to remember.

A second instance of the same shape, and the reason the section is longer than
the test count suggests. A local was in scope in every function declared after
the one that bound it, because the checker removed a function's parameters on
the way out and nothing else. Lowering depended on that: it decides between the
one-value integer `print` and the two-value text one by asking what type an
argument has, and it asked after checking finished, when the table still held
the last function's locals. So the leak was load-bearing — fix the leak and
`println(assessment)` in the flagship example stops compiling at all, because
nothing can tell it is a host string. Each function's scope is now kept under
its own name and lowering is told which function it is in. Worth remembering
because the two halves looked unrelated, and only the flagship example's
end-to-end run in CI connected them.

**5. The Web3 story, decided honestly** — decided, and the decision is now in the
code.

It was the worst of both: documented as a feature, implemented as fixtures. A
program printing a balance produced a transcript indistinguishable from one that
had reached a chain, which for a language whose stated purpose is auditable
workflows is the one failure that matters.

`runtime/web3_provider.js` now does what `ai_provider.js` already did for models:
**live** when `ASTRIXA_WEB3_RPC_URL` is set, **local** otherwise, announced before
the program runs, and never falling back from a configured provider. Live means
real JSON-RPC — `eth_accounts`, `personal_sign`, `eth_getBalance`,
`eth_sendTransaction`, and `web3_sha3` for genuine Keccak-256. The secure runtime
gates a live call on `net.http` and refuses rather than answering locally.

What is honestly still not there:

- **No transaction is ever deployed.** `eth_sendTransaction` reaches a node, but
  nothing emits EVM bytecode, so there is no contract to deploy and no gas to
  meter. The provider is real; the thing a chain would run is not built.
- **`web3.verify` cannot be called at all**, and is refused with the reason. A
  message and a signature are both strings, and the two string representations
  do not fit one import signature. Verifying a signature is secp256k1
  `ecrecover`, which JSON-RPC does not expose.
- **A balance is truncated to 32 bits** and the runtime says so when it happens.
- **`web3.*` still needs a chain to be worth having.** The provider is the
  plumbing; it is not the product.

**6. Async**
Only after 1–5, and only if a real workflow needs it. RFC 0002 is still Draft.

**Astrixcoin (ETH-like chain, user-requested direction)**
Not started. Prerequisites and phased plan: [docs/ASTRIXCOIN_ROADMAP.md](ASTRIXCOIN_ROADMAP.md). Draft contract subset: [rfcs/0013-astrixcoin-contract-subset.md](../rfcs/0013-astrixcoin-contract-subset.md).

**7. Type errors carry no line number — fixed, and the editor now uses them**

Every one of the 52 type errors reported line 0, and so did four in the module
loader — one of which was not found until the editor was made to compare
positions against the compiler's, three weeks and one RFC later. `CompileError` has carried a `line` and a `column` since it was written;
`ast.rs` had no position on any node, so nothing had one to fill in. Nothing
checked either, which is why it survived five releases: there was no test
anywhere — not in 296 compiler tests, 11 language server tests or the CLI — that
read `CompileError::line`.

RFC 0006 fixed it. `Expr`, `Stmt` and `Pattern` are now `{kind, span}`, the lexer
records where each token started, and all 53 sites read a span. About 276
mechanical edits across the parser, the type checker, lowering and the module
loader. `compiler/tests/error_positions.rs` pins the lines, and each of its seven
tests was checked by reverting the spans to see it fail.

Two things came out of it that were not the point:

- **The lexer already had the positions.** It tracks `line` and `column` as it
  scans; `Token` is a bare enum and `next_token()` returned one, throwing them
  away. Recording the token start in `next_token()` gives exact spans without
  touching `Token` or its 142 use sites in the parser. A spanned token was the
  obvious design and cost several times more for the same result.
- **`peek_ahead` clones the lexer** rather than advancing it, so two tokens of
  lookahead cannot move the real position. Nothing enforced that, and a parser
  change that made it advance in place would have corrupted every span subtly —
  wrong columns in exactly the programs that use record literals, with nothing to
  blame it on. `compiler/tests/lexer_positions.rs` pins both invariants.

**The editor now calls the compiler** (RFC 0007). `lsp/` depends on `astrixa` at
run time, which it deliberately did not before, and the manifest comment saying
why has been rewritten next to the thing that invalidated it. The dependency
costs no transitive dependencies at all — the compiler's `[dependencies]` section
is empty — so it is the compiler's code in the binary and nothing else.

`lsp/tests/differential.rs` now checks the thing it said it could not check: the
editor and the compiler agree on **which line**, over the whole corpus, in both
directions. 27 of 27 programs agree. Before this, a type error the editor's six
text rules did not recognise produced no squiggle at all, and the only way to find
out was to run the build.

**Writing that check found three error sites that still reported line 0**, in
module resolution — a module not found, one that would not read, two modules
defining the same private function. The RFC 0006 pass had grepped for `0, 0` on
one line and these are `0,` twice on consecutive lines, so the count of 52 was
right and the coverage was not. An unresolvable import is the most common first
error a person writing an import meets, and the message does not say which import
failed. All four now report the line of the `import` that asked for it.

**The layering is not "delete `diagnostics.rs`".** The editor's messages are often
better than the compiler's, and implementing this found that two of the three
examples were **dead code**: `Use 'let' instead of 'var'` was guarded by a literal
`" var "` search, which cannot match a line-initial `var` — the only way anyone
writes it — and the unclosed-string message was suppressed by a `retain` predicate
written backwards. So the editor is authoritative on explanation and advice, the
compiler on verdict and position, and a text rule that only adds advice fails
safe.

**Repeated errors are grouped, and none is hidden.** `tests/ai_test.ax` calls two
non-existent functions on six lines each: twelve diagnostics for one mistake made
twelve times. They are now two, each naming where else it occurs. Grouping rather
than deduplicating is the whole point — dropping the other five lines would mean a
user fixed one call, rebuilt, and heard about the next one. A message occurring
once is unchanged, so a single-error program prints exactly what it printed before.

**There is no error cascade to suppress, which was worth checking rather than
assuming.** Every rule here is guarded by `Type::Unknown` propagation, so
`let y = zzz + 1` with `zzz` undeclared reports one error and not two: the operand
type comes back `Unknown` and the operator's arm returns without complaining. The
two errors `test_floats.ax` produces are two different operators on two different
lines, not a cascade — an earlier reading of them as one was wrong.

**What is still not done.** The editor delegates for *errors*; its own rules still
fire alongside for hints, and the two are combined by four rules in `merge` that
key on the compiler's verdict and never on its message text. There is no debounce,
so the whole program is compiled on every keystroke — cheap at corpus sizes,
unmeasured at the size of a real file. And the compiler cascades: `var count = 42`
produces three errors where one would do, because a missing binding makes its uses
missing too. That was invisible while the editor did not call the compiler.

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
- `rfcs/0011-control-flow-semantics.md` — Accepted. An audit rather than a feature:
  it records what `return`, `if`/`else if`/`while`/`for`, `match`, `panic`, `exit`
  and `try`/`catch` actually do, and settles four decisions that change behaviour —
  the `return` newline rule, `match`-binding scope, a rejection of `try`/`catch`,
  and `exit` in the host ABI. All four have shipped: the first two and the
  rejection, plus `match`-binding scope as a defect fix, on 2026-10-17, and the
  `exit` ABI change as one coordinated update across the CLI runner, the
  playground and `compiler/tests/host_abi.rs`, with §7 recording what each
  implementation means. Its "Preserved" table is binding on later RFCs,
  its "Open" table is the list of questions it refused to answer, and none of them
  is decided by the status above

Not in place: core team formation, community channels.
