# Changelog

All notable changes to ASTRIXA will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-01-06

### 🎉 Initial Release

**Note: v0.1.0 is now feature-frozen. Only bug fixes accepted. New features go to v0.2.0-dev.**

The first public release of ASTRIXA - a modern programming language for Web, Web3, and AI.

### Added

#### Core Language
- **Lexer**: Complete tokenization with 29+ token types
- **Parser**: Recursive descent parser for contracts, functions, and expressions
- **Interpreter**: Tree-walking interpreter with full expression evaluation
- **Bytecode Compiler**: AST-to-bytecode compilation
- **Stack VM**: Gas-metered virtual machine for deterministic execution
- **Module System**: Import other programs with circular dependency detection

#### Type System
- Primitive types: `int`, `float`, `string`, `bool`
- Blockchain types: `Address`, `U256`
- Collections: Arrays, Maps
- JSON object support
- Type inference for variable declarations

#### Control Flow
- `if`/`else if`/`else` statements
- `while` loops
- `for` loops with range syntax
- `break` and `continue` statements
- Function definitions with return values

#### Smart Contracts
- `contract` keyword for blockchain contracts
- `state` variables for persistent storage
- Gas model for deterministic execution
- Built-in blockchain context (`tx.sender`, `tx.value`, `block.number`, etc.)
- Transaction support with gas limits

#### Standard Library
- **web**: HTTP server framework with routing, middleware, JSON/HTML responses
- **web3**: Wallet management, contract interaction, blockchain queries
- **ai**: Sentiment analysis, text classification, entity extraction (deterministic)
- **json**: JSON parsing and serialization
- **crypto**: Cryptographic hash functions
- **fs**: File system operations
- **net**: HTTP client for making requests
- **io**: Input/output operations

#### Tooling
- **CLI**: Command-line interface for running ASTRIXA programs
- **LSP**: Language Server Protocol implementation for IDE support
  - Syntax highlighting
  - Code completion
  - Error diagnostics
  - Hover documentation
  - Go to definition
- **VS Code Extension**: Full IDE integration
  - Syntax highlighting
  - IntelliSense
  - Real-time error checking
  - Symbol navigation

#### Package Manager
- `astrixa init`: Initialize new projects
- `astrixa install`: Install packages
- `astrixa list`: List installed packages
- `astrixa.toml`: Package manifest
- `astrixa.lock`: Dependency lockfile
- Version resolution and conflict detection

#### WebAssembly Support
- WASM compilation for browser execution
- Sandboxed runtime for security
- Cross-platform compatibility
- Playground for browser-based development

#### Documentation
- **Getting Started**: `docs/intro.md`
- **Installation Guide**: `docs/installation.md`
- **Language Reference**: 
  - `docs/language/syntax.md`
  - `docs/language/types.md`
  - `docs/language/async.md`
  - `docs/language/errors.md`
  - `docs/language/modules.md`
- **Standard Library**:
  - `docs/stdlib/web.md`
  - `docs/stdlib/web3.md`
  - `docs/stdlib/ai.md`
- **Examples**: Token contracts, web servers, AI applications

#### Examples
- `examples/smart_contract_token.ax`: ERC-20 style token
- `examples/package_usage_example.ax`: Package system demo
- Web server examples
- AI sentiment analysis demos
- Math and crypto packages

### Technical Details

- **Language**: Rust (compiler, VM, LSP)
- **License**: MIT
- **Platforms**: Linux, macOS, Windows
- **Architecture**: x86_64, aarch64

### Known Limitations

- Async/await is planned but not yet implemented
- No floating point operations in smart contracts (by design)
- WASM execution is basic (no full stdlib support yet)
- Package registry is local-only (no remote registry yet)
- Error messages could be more helpful

### Breaking Changes

None (initial release)

### Security

- All smart contract operations are gas-metered
- WASM sandbox prevents unsafe operations
- Input validation on all stdlib functions

---

## [Unreleased] - 0.2.0-dev

### Fixed

- **The language server reported an error on `fn main {`.** The rule fired on any
  `fn ` line without a `(`. A parameter list is optional — the parser reads
  `fn main {` as a function with no parameters — and that is the dominant way it
  is written here: 21 of the 35 `.ax` files use `fn main {` against 14 that use
  `fn main()`. So the editor put a red squiggle on the majority of the language's
  own code, and on the form every example in `examples/` is written in. The rule
  now fires only on a declaration with nothing after the name, which is what was
  actually wrong, and the message says so.
- **The language server recommended an API that does not exist.** A line
  containing `ai.infer` produced: *"`ai.infer()` needs a model. Use
  `ai.infer(ai.model(\"name\"), text)"*. Neither `ai.infer` nor `ai.model` is a
  builtin — the three that exist are `ai.generate`, `ai.embed` and `ai.classify`.
  So a user following the hint wrote a program that could not compile, and the
  editor had helped them do it. `tests/ai_test.ax` is written that way, which is
  how it ended up on the uncompilable list. Replaced with a check on a real
  builtin.
- **A quote in a trailing comment was a type error.** The string/number rule read
  both sides of a `+` from the whole line, so `let total = a + b // add "x" later`
  was reported as "Cannot mix strings and numbers" — with the squiggle on the `+`,
  nowhere near the comment that caused it. Comments are now excluded first.
- **`msg`, `tx` and `chain` are no longer treated as defined names.** They were
  seeded into the editor's set of "defined variables" on the reasoning that a
  contract would supply them. Nothing does: the compiler rejects `msg.sender`,
  and `STATUS_REFERENCE.md` lists them under what does not exist. The editor being
  silent is the worst combination available — a person writing a contract gets no
  complaint, and the build is where they find out. It now says which name is
  missing, as a hint, since the compiler's verdict is the authoritative one.

### Added

- **A unary minus, and `==` on two booleans** (RFC 0005). `abs(-42)` was a syntax
  error — "Unexpected token 'Minus' in expression" — and `flag == false` was a
  type error, so a language without a negative number and without a boolean
  comparison is not a language anyone writes arithmetic in.

  These were the recorded reason for four of the nine programs in `tests/` that
  did not compile. `-a * b` is `(-a) * b`, `a * -b` is `a * (-b)`, and `a - -b`
  parses, so unary minus binds tighter than every binary operator and recurses on
  itself; the last is the reason implementations usually leave it out, and it
  makes the feature look absent rather than incomplete.

  A negation is `0 - x` and uses no new instruction: `i32.sub` is the same speed
  and a dedicated `Negate` would be an IR variant, a codegen case and a test for
  one `i32.const`. A record is refused, because a record value is an *address*
  and negating one would negate a pointer. `==` on two records stays refused for
  the same reason.

  `==` on two booleans needs no representation work — a `true` is already
  `i32.const 1`. `print`/`println` accept a boolean for the same reason, which
  was found while implementing: without it a boolean comparison could be used in
  a condition and nowhere else, so the answer could not be printed. That third
  change is scope added after the RFC was written and the record says so.
- **`compiler/tests/vscode_grammar.rs`** — checks the VS Code TextMate grammar
  against the lexer's keywords and the stdlib registry, in both directions. The
  grammar highlighted `http_get`, `http_post`, `parse`, `stringify` and `spawn`,
  none of which exist; `enum`, `const`, `async` and `await` as keywords; `Byte`,
  `List`, `Dict`, `Object`, `Promise`, `Task`, `Option` and `Result` as types;
  and `null` as a constant. It also omitted twelve real builtins, so the most
  ordinary calls in the language did not colour. An editor marking a word as a
  keyword asserts that the word is one.
- **A CI job for the VS Code extension.** It had none, which is why the ROADMAP
  could only say it "is not known to work". It did not work: three `tsc` errors,
  because it was written against the `vscode-languageclient` 7.x API while the
  dependency sat at `^8.1.0`, where `onReady()` was removed and `start()` returns
  a promise rather than a disposable.
- **`lsp/tests/differential.rs`** — runs the editor and the compiler over the same
  corpus and fails on a disagreement in either direction. A false positive (red
  squiggle on a program the compiler accepts) is the one a user pays for most,
  because it teaches them to ignore squiggles. It found the `fn main {` false
  positive above, which affects most of the repository's own programs.

### Added

- **The language server now uses the compiler's diagnostics** (RFC 0007), and
  **type errors carry a source position** (RFC 0006). Before this, all 52 type
  errors reported line 0 — and so did four in the module loader — so
  `let bad = count + "text"` on line 9 of a 12-line file was reported as line 0 in
  the terminal, and a type error the editor's six text rules did not recognise
  produced no squiggle at all. The user found out by running the build.

  `lsp/` depended on the compiler as a dev-dependency only, on the stated
  grounds that its analysis was textual and a hard dependency would hide the
  limitation. The limitation was that there was nowhere to put a squiggle, and RFC
  0006 removed it, so the server now depends on the compiler at run time and uses
  it as the authority on whether a program is valid and where. The dependency
  costs no transitive dependencies at all: the compiler's `[dependencies]`
  section is empty.

  The compiler is authoritative on verdict and position; the editor on
  explanation and advice. `Use 'let' instead of 'var' in ASTRIXA` beats `'var' is
  not declared`, and the division-by-zero warning stays because the compiler does
  not catch division by zero — `let b = a / 0` type-checks and traps at run time.

  Implementing it found that **two of the three "the editor explains better"
  examples were dead code**: the `var` rule was guarded by a literal `" var "`
  search, which cannot match a line-initial `var` — the only way anyone writes it —
  and the unclosed-string message was suppressed by a `retain` predicate written
  backwards. A layer that only sounds better when switched off is not a layer.

  `lsp/tests/differential.rs` now checks what it said it could not: the editor and
  the compiler agree on **which line**, over the whole corpus, in both directions.
  27 of 27 agree. Writing it found **three error sites that still reported line
  0**, in module resolution — the RFC 0006 pass had grepped for `0, 0` on one line
  and these are `0,` twice on consecutive lines, so the count was right and the
  coverage was not. An unresolvable import is the most common first error a person
  writing an import meets, and the message did not say which import failed.

  The original `ai.model` check is now a *recommendation* check: it asserts that
  no message tells the reader to call a function that is not a builtin, asking the
  compiler's own registry rather than keeping a list, so it can no longer pass by
  accident the next time the editor invents a different one. `CompileError` has had
  `line` and `column` since it was written; `ast.rs` had no position on any node
  and so nothing had one to pass.

  Nothing tested either, which is why it survived five releases. There was no
  test in 296 compiler tests, 11 language server tests or the CLI that read
  `CompileError::line` — the value was permanently 0, nothing depended on it,
  and a test that depended on it would have failed the day the first type error
  was written.

  `Expr`, `Stmt` and `Pattern` are now `{kind, span}`; the lexer records where
  each token started; all 53 sites read a span. `compiler/tests/error_positions.rs`
  pins the positions, and each of its seven tests was checked by reverting the
  spans to confirm it fails.

  The lexer already tracked `line` and `column`; `Token` is a bare enum and
  `next_token()` returned one, discarding them. One field in `next_token` gives
  exact spans without touching `Token` or its 142 use sites in the parser. And
  `peek_ahead` clones the lexer rather than advancing it, so lookahead cannot
  disturb a recorded position — an invariant nothing enforced, and one whose
  loss would have produced subtly wrong columns in the programs that use record
  literals. `compiler/tests/lexer_positions.rs` pins it.

  **The editor still does not use any of this.** `lsp/src/diagnostics.rs` re-
  implements a few checks textually because there was nowhere to ask where a
  mistake was, and that excuse is now gone. The editor has not been changed to
  delegate, so a squiggle is still placed by the editor and is still not the
  compiler's line. `lsp/tests/differential.rs` has grown the location check its
  own module comment promised, one-sided for that reason.
- **`fn f(a: int) -> int`, and the annotation is checked** (RFC 0008). A
  parameter could be annotated and a return could not, and the asymmetry was never
  a decision: `Param.ty` is an `Option<Type>` the parser fills in and
  `return_type` was hardcoded to `Void`. 270 annotations existed across 13 `.ax`
  files in this repository, and the parser rejected every one.

  It is checked, not advisory. A mismatch names both types at the line of the
  offending `return` — a function with one wrong return out of six is a different
  problem from one where all six are wrong — and a declared return with no `return`
  in the body is an error, which is the declaration form of the `i32.const 0;
  return` bug this syntax once caused.

  **What it does not do, because the obvious reading of the count is wrong:** it
  unblocks one file. `examples/math-package` compiles and is off the
  uncompilable list. Stripping the annotations from all 13 files leaves *zero* that
  compile — the other 12 are each blocked on a different missing feature
  (`export type`, `fn Name::method()`, tuple returns, a `?:`). The other 249
  annotations are in files the parser never reaches. What the change does buy is
  that thirteen files now report the thing actually wrong with them instead of
  `function 'X' has no body`, and the footgun cannot recur.

  Two messages were wrong in a way this surfaced: `fn Server::new()` was reported
  as a function with no body, when the problem is the `::` two characters earlier;
  and `-> (string, string)` was reported as a missing type name when it is a tuple.
  Both now say so, which is what let the acceptance test distinguish them from a
  real annotation problem at all.

  `compiler/tests/return_annotations.rs` counts annotations by *parsing*, because
  three text counts were wrong: `grep -E 'fn .*-> '` gives 271 and misses `pub
  fn` (`stdlib/fs.ax` contains Rust, and a `.ax` file is not required to be
  ASTRIXA); every `->` in every file is 337, the rest being prose in trailing
  comments and match arms; and counting `fn`-leading lines is 270, which misses
  a declaration written across lines.
- **Repeated diagnostics are grouped instead of listed.** `tests/ai_test.ax` calls
  two non-existent functions on six lines each, and the compiler reported twelve
  errors for one mistake made twelve times. They are now two, each naming the
  other five lines:

  ```
  TypeError in tests/ai_test.ax:7
  no function named 'ai.model'. ...
    and 2 more on lines: 10, 13
  ```

  **Grouping, not deduplication.** Deduplicating would show one error and drop
  five lines; the user would fix the first call, rebuild, and be told about the
  second — the one thing a compiler must not make a user do. A message occurring
  once is byte-identical to before, so nothing downstream can change, and
  `compiler/tests/error_grouping.rs` checks that directly as well as checking
  that every line is still named.

- **Every markdown file is now checked against the language it documents.**
  `compiler/tests/docs_builtins.rs` reads all 32 of them and fails on a fenced
  `astrixa` block that shows a call to a function which does not exist, asking
  `astrixa::stdlib` rather than keeping a list — so a new builtin needs no change
  to the test.

  It exists because of a program in the corpus. `tests/ai_test.ax` is written to
  call `ai.model` and `ai.infer`, neither of which has ever been a builtin, and it
  got that way from a documentation file. That file has since been corrected, which
  is not the same as the problem being solved: a doc that grows a phantom function
  between revisions produces no failure, which is the same shape as the editor
  highlighting `http_get`, and took a test to find.

  It found **1,300 lines of design sketch presented as reference**:
  `docs/stdlib/ai.md` documenting 26 non-existent functions,
  `docs/stdlib/web3.md` describing an ethers-style API that is not what was built,
  `docs/language/async.md` a `Promise` model whose RFC is still Draft, and
  `docs/language/errors.md` a `Result` type that does not exist. Each now carries a
  banner saying so and pointing at the file that is correct, rather than being
  rewritten — recording the target is the purpose of those files, and a reader
  arriving at one now learns in the first three lines that it does not compile.

  `lsp/LSP_GUIDE.md` was the exception and the interesting case: it presented
  `ai.model` and `ai.infer` as the example of what the editor's features are *for*.
  Its example now uses a real builtin.
- **Two tests that check the numbers in `docs/ROADMAP.md`.** The status header
  said 294 compiler tests when the suite runs 296, and its split said 266
  integration against 28 unit where it is 268 and 28. A paragraph lower down said
  the 27 programs in `tests/` "are run by nothing. Sixteen compile, twelve do
  not", two paragraphs after the same document described the test that runs all
  27 of them. And a sentence in the previous revision of this file said 19 corpus
  programs run against a table holding 17.

  None of that needed a bug report. A count is not a build artifact: it is true
  when written and false the moment the next test lands, and every commit that adds
  a test makes it stale without touching it.

  `compiler/tests/docs_claims.rs` counts `#[test]` in `compiler/tests/`,
  `compiler/src/`, the two language server test files and `astrixa-cli/src/`, and
  compares all seven figures against the header. `compiler/tests/corpus.rs` counts
  its own `CORPUS` table and compares the three numbers in the corpus paragraph.
  Both were checked by changing the number and watching the right claim fail.

### Changed

- **`web3.*` are no longer hardcoded fixtures.** Every one returned a constant
  from the runtime process — a fixed address, a SHA-256 standing in for a
  signature, one ETH, a random transaction hash — and a program printing one
  produced a transcript indistinguishable from one that had reached a chain. That
  is the specific failure this project exists to prevent, and it was the state
  the ROADMAP called "the worst of both: documented as a feature, implemented as
  fixtures".
- They now go through `runtime/web3_provider.js`, in the same shape as the AI
  provider: **live** when `ASTRIXA_WEB3_RPC_URL` is set, **local** otherwise, and
  the runtime prints which before the program runs. A configured provider never
  falls back — an unreachable endpoint, a node that refuses, and an HTTP error all
  fail the program, because a silent fallback would let a workflow approve a
  transaction against a fabricated balance.
  - **Live:** `eth_accounts` for `wallet`, `personal_sign` for `sign`,
    `eth_getBalance` for `balance`, `eth_sendTransaction` for `send`, and
    `web3_sha3` for `keccak` — which is genuine Keccak-256, unlike the local
    answer.
  - **Local:** the previous constants, now named as constants in the banner and
    overridable via `ASTRIXA_WEB3_MOCK_*`, so the counterfactuals are reachable
    without a node.
  - The secure runtime gates a live call on `net.http`, asked for at the call
    rather than at construction, and its `web3.verify` — which returned 1 for
    every input, telling a program its signature was good when nothing had been
    verified — now compares a hash and is labelled local.
- **`web3.verify` is now refused rather than compiled.** It takes a message and a
  signature, both source-level strings, and the import is declared with four
  machine parameters. A literal pushes a `(ptr, len)` pair and a host string
  pushes one pointer, so the operand count depends on which the program passed
  and neither combination matched: `type mismatch in call, expected [i32, i32,
  i32, i32] but got [i32, i32, i32]`. No single signature accepts both. It is a
  type error naming the cause instead of a valid-looking program producing an
  unloadable module. This is also why the secure runtime's always-1 `verify` was
  unreachable, which is the only reason it could look harmless.
- **A truncated balance is announced.** A balance is 256-bit wei and the builtin
  returns one `i32`. The low bits were kept silently, producing a number that
  looks like a balance and is not — and a program comparing it against a limit
  would be reasoning about the wrong value. The runtime now says when it has
  truncated, and what a truncated balance may not be used for.

### Fixed

- **A function name was not a value, and using one said nothing.** `fn main {
  helper }` — naming a function without calling it — compiled, reported "Parsing
  successful", and emitted `local.get $helper` for a local that does not exist.
  The type checker registered a function's name in its symbol table as its return
  type, which is what makes `f` resolvable as an expression at all, and returned
  that type for a bare read of the name. The comment on that branch said the
  mistake "is rejected separately, by the call check" — true of `f(x)`, and false
  of a bare `f`, because `Expr::Call` is a different variant the call check never
  saw.

  The error arrived from an assembler and named a *local*, so it read as a codegen
  fault rather than a misspelling. It is now rejected at the type checker with
  `'helper' is a function, not a value: write 'helper()' to call it`. Two of the
  twenty-seven programs in `tests/` hit it.

  A local may shadow a function without being mistaken for one, which is tracked
  explicitly rather than by comparing types: `fn f { return 1 }` and `let f = 42`
  are both `Int`, so an implementation that told them apart by type rejected the
  local. The first version of this fix did exactly that.
- **`len` on an array returned the wrong number.** `len` is one host import and
  two meanings: the runtime's is a NUL-terminated cstring reader, which is right
  for a host string and wrong for an array. An array is a length word followed by
  the elements, so scanning that memory for a zero byte reads the high bytes of
  the length. The old answer was arithmetic rather than subtle — the header of
  `[1, 2, 3]` is `03 00 00 00`, so byte 1 is a zero and the scan stopped one byte
  in, and `len` returned 1.

  Every array length in a program was wrong by an amount that depended on the
  length itself, and a loop bounded by one ran once. A "mean" or a "sum" over an
  array returned its first element, which reads as a program that works. The
  compiler knows which of the two it is holding, and the module already had the
  instruction for the other reading: `ArrayLen` reads the length word. It was
  written alongside the array instructions and never emitted, so this is the dead
  half being used — one `i32.load offset=0`, no host import, no runtime change.
- **Two of the four project templates generated projects that did not build.**
  `astrixa new --template web3` began `import crypto`, and there is no
  `crypto.ax` — crypto functions are called bare, so it failed with
  `ImportError: Module 'crypto' not found in search paths`. `--template ai`
  called `predict` from `main` before declaring it (functions are registered as
  they are walked) and did `sum = sum + data`, adding an array to an integer. A
  template is the first ASTRIXA anyone reads, and its whole job is to show the
  language working.
- **`astrixa --version` reported `0.1.0`** while the crate it is built from was
  `0.2.0-dev`, because the string was typed into `main` rather than read from the
  manifest. It now reads `CARGO_PKG_VERSION`, so the two cannot drift.
- **A `match` arm whose body leaves no value.** Every arm stored its body's value
  into one result slot, and a void call leaves nothing to store — so
  `match x { 2 => println(1) }` compiled, reported success, and produced a module
  that no WebAssembly assembler accepts: `type mismatch in local.set, expected
  [i32] but got []`. The error named a local rather than the `match`, so it read
  as a codegen fault rather than a wrongly accepted program. An arm that leaves
  nothing is given a zero first, which nothing reads when the `match` is in
  statement position. Nothing caught it because nothing tested a `match` at all;
  `match_arms.rs` does now.
- **A builtin's argument count is checked.** `StdlibFunction` has carried a
  `param_count` since the registry was written and nothing read it, so calls to
  builtins were never measured against it while calls to declared functions were.
  `print("a", 1)` reports `'print' expects 1 argument, got 2` instead of
  compiling.
- **A function body is now required.** The parser fell back to an empty body when
  it did not find `{` after the parameter list, and then skipped the unread
  tokens as unrecognised. Anything that left it looking for a body was silently
  emptied rather than rejected.
- **A token that cannot begin a declaration is now an error.** The top-level
  loop advanced past anything it did not recognise. A mistyped declaration
  disappeared; and because `contract` is not a keyword and a block is not a
  declaration, a contract-shaped program compiled to a module made of the `fn`s
  inside it, with no contract in the output and no error. Both are now reported,
  and the `contract` case says the contract language is absent rather than
  reporting a stray identifier.
- **A name is not in scope in another function.** The checker removed a function's
  parameters when it finished it and nothing else, so a `let` inside a body stayed
  bound for the rest of the file. A function written after it would resolve a name
  that does not exist at runtime.
- **Diagnostic help text is printed.** `CompileError::help` was written by the
  compiler and never displayed, so every hint it carried was invisible.
- **`Token::describe`** for naming a token in a diagnostic, rather than
  `Debug`'s `Number(5)` / `LBrace`.

The second of the first three is why `docs/STATUS_REFERENCE.md` described the
contract language as a proof-of-concept: contract-shaped source compiled to
something that looked like a compiled contract. Both bundled example packages are
affected by the third - they are written with `-> int`, which has no syntax, and
every one of their twelve functions compiled to `i32.const 0; return`. They now
fail with an error naming the annotation, and are listed in
`KNOWN_UNCOMPILABLE_EXAMPLES`.

The arity check is worth a note on its own, because the failure was not reliably
a failure. An extra operand normally leaves the module invalid, so `println("a",
1)` was caught by any assembler — eventually, and with an error that said nothing
about the cause. Give the call two integers instead and it consumes the two most
recent, leaving the string's own pointer and length shifted by one. The types
still line up, the module validates, and `print("a", 1)` reports success, runs,
and prints an empty line with the `1` discarded. So the wrong answer was reliably
reachable and the rejection was not guaranteed.

`param_count` is the argument count **as written in source**, not the number of
machine parameters the import is declared with. A string reaches the host as a
`(ptr, len)` pair, so `web3.sign` is imported as `(param i32 i32)` and called with
one argument. `web3.verify` was recorded as 4 — the machine count for a message
and a signature — and is 2; enforcing the registry as it stood would have
rejected every correct call to it. The field now says which count it holds.

The scope fix has a second half, which is the more interesting one. Lowering
chooses between a one-value `print_int` and a two-value `println` by asking what
type an argument has, and it asked *after* checking finished - when the symbol
table still held the last function's locals, because of the bug above. The leak
was load-bearing: correcting it alone makes `println(assessment)` in the flagship
example fail to compile, since nothing can then tell that a local is a host
string. Each function's scope is now kept under its own name in `TypeEnv`, and
lowering is told which function it is lowering.
`a_local_is_printed_as_the_type_it_has_in_its_own_function` covers it, and is
sensitive to the scope being right rather than merely present.

### Language

- **`struct` declarations and field access.** `struct Point { x: int, y: int }`,
  built with `Point { x: 3, y: 4 }`, read with `p.x` and written with `p.x = 10`.
  See RFC 0004. A record is a block of one `i32` per field, allocated by the same
  bump allocator arrays use, and a record value is the address of its first field
  — so no host function is involved, no runtime changed, and a record crosses a
  function boundary like any other value.

  Four properties worth stating, three of which are limits:

  - **Reference semantics.** `let q = p` binds the same block, so a write through
    `q` is visible through `p`. Chosen because arrays already behave this way and
    the allocator has no `free`, so copying on every binding would leak. It means
    there is no ownership and no borrow checking.
  - **Every field is annotated, and every field is named at construction.** A
    field's position in the block is its address, so its type cannot be inferred
    and the block's size is fixed before any value exists. A field left out of a
    literal is an error rather than a zero.
  - **Nominal, not structural.** Two records with identical fields are different
    types, and a value of one is not accepted where the other is expected.
  - **A field cannot hold text.** One slot, and a string is a `(ptr, len)` pair —
    the same limit an array element has. An array of records is refused for the
    same reason: `a[0]` is typed an integer, so `.x` on it would be reading a
    field of an integer.

  `a.b` is a module-qualified call when a parenthesis follows and a field read
  when one does not. That needs no disambiguating rule beyond the parenthesis,
  because the language has no function values and a field can never be called. A
  record literal is harder: `if ok { ... }` is an identifier followed by a brace
  too, so the literal needs a name and a colon after the brace before it is one.

- **`break` and `continue`**, in any loop including nested ones. `break` leaves
  the innermost loop only, resolved against the label depth each loop was entered
  at rather than a fixed depth. `continue` in a `for` loop still advances its
  variable, which it did not when the increment sat at the bottom of the body.
- **Arrays of integers** - literals `[1, 2, 3]`, reads `a[i]`, writes `a[i] = v`,
  and passing an array to a function. An array is an address in linear memory,
  allocated by a bump allocator written in WebAssembly, so no host function is
  involved and every runtime works unchanged. Memory grows but is never freed,
  and indices are not bounds-checked.
- **Type annotations** on parameters and locals - `fn total(xs: Array, n: Int)`
  and `let t: Int = 0`. Names are `int`, `float`, `bool`, `string`, `array`, in
  any capitalisation. Where an annotation is absent, a parameter is still typed by
  its callers.
- **Optional `;` statement terminator.** A semicolon after a statement is
  accepted and means nothing; statements are otherwise read by looking for the
  next keyword or `}`.

### Tooling

- `import` resolves modules, enforces `export`, and gives real `stdlib/math.ax`
  and `stdlib/risk.ax` to work with.
- The compiler has one pipeline entry point, used by the `astrixa` binary, the
  CLI and the browser playground, so those three cannot drift apart. The LSP
  does **not** share it - it has no dependency on the compiler crate and matches
  patterns textually, so its diagnostics are a lint pass rather than the
  compiler's own. See `docs/STATUS_REFERENCE.md`.
- The browser playground compiles and runs ASTRIXA in the page.
- CI runs five jobs - compiler, LSP, CLI, runtime, playground - and gates on
  format and clippy.

### Fixed

- **`&&` and `||` short-circuit.** They were compiled to `i32.and` and `i32.or`,
  so the right operand was always evaluated.
- **`for` loops are half-open**, and no longer lower to `while i < end`.
- **A `break` outside a loop** is a type error rather than a branch to a label
  that does not exist.
- The LSP handles stdio framing, `file://` URIs, and exits when its input closes.
- The runtime reports which AI provider served an answer, and fails loudly rather
  than silently falling back to a mock.

### Known limitations

- Five of the six examples in `examples/` compile; the five in `examples/wip/`
  do not. They are listed, with the reason for each, in
  `KNOWN_UNCOMPILABLE_EXAMPLES` in `compiler/tests/wat_validity.rs`, and that
  test fails if the list goes stale. Records did not change this: four of the five
  need a `contract` declaration form, which the language still has no way to
  write, and the fifth needs a module that does not exist. `ROADMAP.md` item 1
  now says what each one needs, verified against the source rather than the list.
- No 64- or 256-bit integers, no freeing of array or record memory, no
  `contract` declaration, and no ambient values such as `msg` or `tx`.
- A record field cannot hold text, and an array cannot hold records. Both are the
  same limit: one slot, and a string is a `(ptr, len)` pair.
- A `match` arm whose body is *text* — `2 => "hi"` — still compiles to a module
  that fails WebAssembly validation, because the arm leaves two values and the
  result slot stores one. The void-call case above was fixed; this is the
  remaining half of the same question, and it is the same limitation a string
  local has. Pinned by a characterisation test in `match_arms.rs` so it is
  reported rather than rediscovered.
- The two directories under `examples/` that look like installable packages —
  `math-package` and `ai-tools-package` — are not usable. Their `astrixa.toml`
  lacks the `[package]` table the CLI's config loader requires, their `.ax`
  source uses a `-> type` syntax that does not exist, and nothing reads
  `modules/` during a build anyway.

### Focused Direction
- Refined Astrixa’s positioning around a clearer mission: secure, auditable AI-assisted workflows for Web3 applications.
- Added a focused transaction-approval example to make the intended use case easier to understand.
- Updated the introductory docs and README to emphasize the problem-solving direction over broad feature claims.
- Added an initial validation path for the example to support future iteration.
- Documented a repeatable check to rebuild and run the example after meaningful changes.

### Planned for v0.2.0
- Async/await implementation
- Error handling with try/catch
- Optional types (`T?`)
- Result types (`Result<T, E>`)
- Pattern matching
- Multi-chain support (Solana, Cosmos)
- Remote package registry
- Improved error messages
- More stdlib functions

---

**Note**: This is the first public release. Future versions will maintain backward compatibility where possible, but breaking changes may be necessary for v0.x releases.

For the full roadmap, see [ROADMAP.md](ROADMAP.md).

[0.1.0]: https://github.com/Podamekalajagadeesh/astrixa-lang/releases/tag/v0.1.0
