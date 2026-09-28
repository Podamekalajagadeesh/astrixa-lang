# 10-Minute Getting Started with ASTRIXA

Welcome! In 10 minutes you'll have ASTRIXA compiling and running real programs.

## What is ASTRIXA?

ASTRIXA is an experimental programming language for unified Web, Web3, and AI development. It compiles to WebAssembly, offering memory safety and deterministic execution.

This page describes the compiler as it actually behaves today. Where a feature is
planned but not implemented, it says so rather than showing code that will not
compile.

## Prerequisites

- **Rust 1.70+** — for the compiler ([rustup.rs](https://rustup.rs/))
- **Node.js 16+** — for the runtime ([nodejs.org](https://nodejs.org/))
- **WABT** — to assemble the generated WebAssembly text into a binary
- **Git**

## Installation

1. Clone the repository:
   ```bash
   git clone https://github.com/Podamekalajagadeesh/astrixa-lang.git
   cd astrixa-lang
   ```

2. Build the compiler:
   ```bash
   cd compiler
   cargo build --release
   cd ..
   ```

3. Install WABT, which turns the compiler's `.wat` output into a `.wasm` binary:
   ```bash
   npm install
   ```

4. Verify the installation:
   ```bash
   ./compiler/target/release/astrixa --version
   ```

## One step worth understanding

The compiler emits WebAssembly **text** (`.wat`), and the runtime executes
binary (`.wasm`), so the two have to meet in the middle:

```bash
astrixa program.ax                 # writes program.wat
npx wat2wasm program.wat -o program.wasm
node runtime/run.js program.wasm
```

`./scripts/run_primary_example.sh` does all three for the flagship example.

## Hello World

Create `hello.ax`:
```ax
fn main {
  print("Hello, ASTRIXA!")
}
```

Compile and run:
```bash
./compiler/target/release/astrixa hello.ax
npx wat2wasm hello.wat -o hello.wasm
node runtime/run.js hello.wasm
```

Output:
```
Hello, ASTRIXA!
```

`print` writes without a trailing newline; `println` adds one. Both accept a
string or an integer, and the compiler picks the matching host call for you.

## The flagship example

`examples/ai_transaction_approval.ax` is the clearest end-to-end program in the
repository — a scoring function, a threshold, and an explicit decision:

```bash
./scripts/run_primary_example.sh
```

```
Workflow: AI-assisted transaction approval
Transaction reason code: 1
AI risk assessment: positive
Approval score: 90
Decision: APPROVE
```

The score and the decision are computed, not written into the `print` calls.
Change `reason_code` to `2` in `main` and the same program reports score `40`
and `Decision: REJECT`, because `analyze_reason` only special-cases `1`.

`AI risk assessment` is the verdict the runtime's classifier returned, and the
score follows it: any verdict other than `positive` costs 30 points, which is
enough to turn a reason code that would otherwise approve into `REJECT`. The
program compares the verdict against a string literal with `!=`; because the
verdict is a string the host returned, the compiler asks the host for its length
before comparing the bytes.

## AI primitives

Builtins such as `ai.generate` and `ai.classify` return a string that the
runtime wrote into the module's memory, which is why they can be printed
directly:

```ax
fn main {
  print("[AI] Generating text...\n")
  let response = ai.generate("Explain ASTRIXA in one sentence")
  println(response)

  print("[AI] Classifying sentiment...\n")
  let sentiment = ai.classify("This is amazing!")
  println(sentiment)
}
```

Compile it as above and the output is:

```
[AI] Generating text...
[AI Generated] Response to: "Explain ASTRIXA in one sentence"
[AI] Classifying sentiment...
positive
```

`examples/ai.ax` is a slightly longer version of this, adding `ai.embed`.

### Where AI answers come from

The `ai.*` builtins answer from one of two places, and the runtime says which:

| `ASTRIXA_AI_API_KEY` | Behaviour |
| --- | --- |
| unset | **Local.** `ai.generate` quotes the prompt back, `ai.embed` returns a placeholder vector, and `ai.classify` returns `positive`. No network access. |
| set | **Live.** The answer comes from an OpenAI-compatible endpoint over HTTP. |

The runtime prints which one is in effect before the program runs:

```
🧠 AI provider: mock (no ASTRIXA_AI_API_KEY set; answers are constants from this process)
```

**A configured provider never falls back to the local answers.** If the endpoint
is unreachable, returns an error, or answers with something the program cannot
interpret, the run fails. A quiet fallback would be the worst available failure
here: a workflow would approve a transaction on a verdict the runtime invented,
and the transcript would be indistinguishable from one that consulted a model.

To use a real provider, point it at one:

```bash
ASTRIXA_AI_API_KEY=sk-... \
ASTRIXA_AI_BASE_URL=https://api.openai.com/v1 \
ASTRIXA_AI_MODEL=gpt-4o-mini \
node runtime/run.js program.wasm
```

| Variable | Default |
| --- | --- |
| `ASTRIXA_AI_API_KEY` | unset, which selects the local answers |
| `ASTRIXA_AI_BASE_URL` | `https://api.openai.com/v1` |
| `ASTRIXA_AI_MODEL` | `gpt-4o-mini` |
| `ASTRIXA_AI_EMBED_MODEL` | `text-embedding-3-small` |
| `ASTRIXA_AI_CLASSIFY_LABELS` | `positive,negative,neutral` |
| `ASTRIXA_AI_TIMEOUT_MS` | `15000` |

`ai.classify` has no way to be told which labels are valid, so the runtime asks
the model for exactly one word from `ASTRIXA_AI_CLASSIFY_LABELS` and checks the
answer against that list. An answer outside it is an error, not a value to pass
on: a verdict the program cannot interpret would take the other branch of a
comparison like `risk == "positive"` and produce a decision that looks
meaningful and is not.

To exercise the rejection path without a provider, change the local answer:

```bash
ASTRIXA_AI_MOCK_CLASSIFY=negative node runtime/run.js program.wasm
```

Under `run_secure.js` a live provider needs the `net.http` capability, because
reaching a hosted model is outbound network access:

```bash
ASTRIXA_ALLOW_NETWORK=1 ASTRIXA_AI_API_KEY=sk-... node runtime/run_secure.js program.wasm
```

Without it, the call is refused and the program produces no decision at all.

A string from the host has no length known at compile time, so it cannot be
concatenated. `"prefix: " + ai.generate("x")` is a compile error that says so;
print the value on its own line instead.

## Web3 primitives

The Web3 builtins work the same way, returning strings the runtime provides:

```ax
fn main {
  let address = web3.wallet()
  println(address)
}
```

Output:
```
0x742d35Cc6634C0532925a3b844Bc9e7595f0bEb5
```

The Web3 builtins are still mocks. They return canned addresses, signatures and
hashes from the runtime process, and — unlike the AI builtins — they have no
live provider to switch to.

## Capability-gated filesystem access

`runtime/run_secure.js` is default-deny: it refuses file access unless you grant
the capability through the environment.

Create `secure.ax`:
```ax
fn main {
  let contents = fs.read("data.txt")
  println(contents)
}
```

Run it with the capability:
```bash
./compiler/target/release/astrixa secure.ax
npx wat2wasm secure.wat -o secure.wasm
ASTRIXA_ALLOW_FS_READ=1 node runtime/run_secure.js secure.wasm
```

Without `ASTRIXA_ALLOW_FS_READ`, the `fs.read` call is refused with
`SecurityError: Operation denied: fs.read`. The capability names the runtime
recognises are `ASTRIXA_ALLOW_FS_READ`, `ASTRIXA_ALLOW_FS_WRITE`,
`ASTRIXA_ALLOW_FS_DELETE`, `ASTRIXA_ALLOW_WEB3`, `ASTRIXA_ALLOW_NETWORK` and
`ASTRIXA_ALLOW_PROCESS_EXIT`.

`ASTRIXA_ALLOW_NETWORK` is what a live AI provider needs, since reaching a
hosted model is outbound network access. It is the one capability the runtime
declared from the start and had no use for until the provider landed, which is
why it is worth noting that the refusal is enforced per call rather than
decided when the module is loaded: a program holding a live provider is refused
at the call that would have left the machine, not earlier.

## Partly implemented

Each item below is either accepted but does less than its syntax suggests, or
refused outright with a diagnostic. Nothing here compiles to a module that
silently produces the wrong answer: where the compiler cannot do the right
thing, it stops and says so.
`compiler/tests/wat_validity.rs` keeps an explicit list of the example files
that still do not compile, so the gap is tracked rather than forgotten.

- **Contracts.** `contract` and `state` declarations are accepted, and a method
  with untyped parameters compiles to a normal exported function. Two limits
  matter: typed parameters are a syntax error
  (`fn transfer(to: Address, amount: U256)` fails with "Expected parameter
  name"), and a `state` declaration is dropped — it produces no storage, so
  `balances[sender]` has nothing behind it. The contract examples in
  `examples/` do not compile yet.
- **EVM bytecode generation.** The `web3.*` builtins are host calls made by the
  runtime. There is no contract-to-EVM compiler.
- **`input()`.** Declared and compiles, but the runtime prints a warning and
  returns 0 rather than reading a line.
- **String concatenation.** `"a" + "b"` is a compile error. It used to compile
  without concatenating: `println("hello" + "world")` printed `world` followed
  by uninitialised memory. Print the values on separate lines instead.
- **`len()` on a string literal.** Also a compile error, and the diagnostic
  says why. `len` takes a single pointer and reads to the NUL terminator, while
  a literal arrives as a `(ptr, len)` pair with no terminator, so the two do not
  line up. `len` does work on a string returned by the host, which is a single
  NUL-terminated pointer:

  ```
  let generated = ai.generate("Explain ASTRIXA in one sentence")
  println(len(generated))   // the byte length of the response
  ```

- **String comparison.** `==` and `!=` work between two text values, including
  when one of them came from the host, because the compiler asks the host for the
  length of a host string and then compares the bytes:

  ```
  let risk = ai.classify("routine payroll transfer to a known payee")
  if risk == "positive" {
    println("low risk")
  } else {
    println("needs review")
  }
  ```

  This is the one place where the two string representations have to be
  reconciled, and it is why the restriction above is a compile error rather than
  a runtime surprise. Two limits remain: the ordering comparisons (`<`, `>`,
  `<=`, `>=`) still require two integers, and a host string cannot be passed to
  a user function, because those parameters are integers. Reduce the comparison
  to a boolean or a `0`/`1` flag in the function that has the string to hand, and
  pass that instead.

## Not implemented

- **`use` / package resolution.** A module loader exists, but `use std::fs` is
  not wired into the compile pipeline. `fs.read` still works because it is
  resolved as a builtin rather than through an import.
