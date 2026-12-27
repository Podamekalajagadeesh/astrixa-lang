# ASTRIXA

An experimental language for building secure, auditable AI-assisted workflows in web, web3, and automation systems.

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.70%2B-orange.svg)](https://www.rust-lang.org)
[![GitHub Stars](https://img.shields.io/github/stars/Podamekalajagadeesh/astrixa-lang?style=social)](https://github.com/Podamekalajagadeesh/astrixa-lang)

---

## Mission

Astrixa exists to make high-stakes workflows easier to express and trust. The first target is AI-assisted approval flows where intent, policy, and runtime constraints need to stay clear in one place.

Modern teams often need to combine user intent, AI-style reasoning, and security checks in a single workflow. Astrixa aims to make that pattern easier to read, review, and verify.

The guiding principle is simple: **Problem First → Solution Second → Technology Third**.

## Primary Example

The initial example focuses on a transaction approval workflow that combines a simple scoring model with an explicit approve/reject decision. You can find it in [examples/ai_transaction_approval.ax](examples/ai_transaction_approval.ax) and compile it with:

For the thinking behind this focus, see [docs/STRATEGY.md](docs/STRATEGY.md) and [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md).

```bash
./compiler/target/release/astrixa examples/ai_transaction_approval.ax
```

For a guided first run, use:

```bash
./scripts/run_primary_example.sh
```

To validate the same workflow (compile + runtime + counterfactual checks), run:

```bash
./scripts/validate_example.sh
# or: npm run validate:example
```

---

## Features

✅ **AI-native** — Built-in sentiment analysis, embeddings, classification, with a runtime that names the provider that answered  
✅ **WASM-based** — Compiles to WebAssembly, runs anywhere (browsers, servers, edge)  
✅ **Capability-secured** — Fine-grained permissions for filesystem, network, AI operations  
✅ **Fast compilation** — Rust-powered compiler  
✅ **Validated workflow** — Primary AI approval example covered by regression tests

🚧 **Web3-native** — *not yet.* The language has no `U256`, no `Address` type, and
no way to read a field such as `msg.sender` or a string-keyed `state` map, so no
contract example compiles. The ones that come closest are in
[`examples/wip/`](examples/wip/README.md), each with the reason it does not build
yet. There is no gas metering: the code for it was removed, because it measured
the interpreter that was also removed. Planned chain direction: [docs/ASTRIXCOIN_ROADMAP.md](docs/ASTRIXCOIN_ROADMAP.md).

---

## Project Status

| Component | Status |
|--------|--------|
| Language core | ✅ Alpha — loops, `break`/`continue`, arrays, records and `p.x`, type annotations, `import`, and text as a value (`let s = "hi"`, `fn f(m: string)`, `-> string`) |
| WASM backend | ✅ Alpha |
| Standard library | 🧪 Experimental (provisional category-specific builtin/import counts in `spec/host-abi-v0.md`) |
| CLI | 🧪 Experimental — exercised end to end in CI |
| LSP | ✅ Working — protocol tests drive the real binary over its pipes |
| Browser playground | ✅ Working — runs the compiler in the page, driven in CI by headless Chrome |
| Module imports | ✅ Working — `import`/`export`, with two real stdlib modules |
| Contract language | 🚧 Not implemented |
| Astrixcoin contract language (for separate chain) | 🚧 Experimental MVP compiler subset — RFC 0013 local runner/compiler hooks (`contract/state/event`, `Address/u256/u64/bytes32/map`, `msg/tx/block`, `require/revert/emit`, ABI JSON); no VM/gas/storage persistence/ledger/consensus/chain; not a production blockchain VM |
| VS Code extension | 🚧 Source only — ~420 lines in [`astrixa-vscode/`](astrixa-vscode/), including a TextMate grammar. CI installs its dependencies and runs `tsc` over it, and `compiler/tests/vscode_grammar.rs` checks the grammar against the compiler, but it is not published and has not been launched against a real editor |
| Package manager | 🚧 Local only — `add`/`remove`/`list` and a lockfile work against the filesystem; no registry, and `--version` is recorded and ignored |
| Freeing array memory | 🚧 Not implemented — the allocator only grows, so a record or array built in a loop exhausts memory |
| Text in a field or array element | ✅ Working — a `string` field and an array of text both hold one pointer, and an index is typed by what the array holds (RFC 0010). A record field of type `array` is still an array of integers, because there is no `array<string>` to write |

---

## How to Run

ASTRIXA is currently version `0.2.0-dev`. Standalone binary installers and
archives have not yet been published; check the
[GitHub Releases](https://github.com/Podamekalajagadeesh/astrixa-lang/releases)
page for assets that are actually available. Do not treat the release workflow
or documented target list as a published download. Once verified release
assets are available, installation will not require Rust or a repository
checkout.

For now, use the local source build below. This is the developer/preview
fallback, not a binary download.

### First Milestones

1. Build the compiler and confirm the CLI is available.
2. Run the transaction-approval example to see the core workflow in action.
3. Read the introduction and examples guide for the broader context.

### Source-build prerequisites
- **Rust stable** — [Install Rust](https://rustup.rs/). CI builds with `stable`,
  and the formatting and lint gates both move with the toolchain, so a pinned old
  version is not the same thing as a known-good build
- **Node.js 16+** — [Install Node.js](https://nodejs.org/)
- **Git** — [Install Git](https://git-scm.com/)

### Build and Run from Source (Local)

```bash
# 1. Clone repository
git clone https://github.com/Podamekalajagadeesh/astrixa-lang.git
cd astrixa-lang

# 2. Build compiler (one-time, 3-5 minutes)
cd compiler
cargo build --release
cd ..

# 3. Verify installation
./compiler/target/release/astrixa --version

# 4. Run the primary example
./compiler/target/release/astrixa examples/ai_transaction_approval.ax
./scripts/run_primary_example.sh
```

**Expected output:**
```
Workflow: AI-assisted transaction approval
Transaction reason code: 1
AI risk assessment: positive
Approval score: 90
Decision: APPROVE
```

The score and the decision are computed by the example, not written into it.
Change `reason_code` in `main` and both follow: reason code `2` is not
special-cased by `analyze_reason`, so it scores `40`, falls under the `75`
threshold, and the workflow prints `Decision: REJECT`.

`AI risk assessment` is the verdict the runtime's classifier returned, and the
score follows it too: any verdict other than `positive` costs 30 points, which
is enough to turn a reason code that would otherwise approve into `REJECT`. The
program compares the verdict against a string literal with `!=`; because the
verdict is a string the host returned, the compiler asks the host for its length
before comparing the bytes.

### Talking to a real model

Out of the box the `ai.*` builtins answer from constants inside the runtime
process, and the runtime says so before the program starts:

```
🧠 AI provider: mock (no ASTRIXA_AI_API_KEY set; answers are constants from this process)
```

Set `ASTRIXA_AI_API_KEY` and the same builtins call an OpenAI-compatible
endpoint instead:

```bash
# `astrixa` emits WebAssembly *text*; the runtime executes *binary*, so
# wat2wasm sits between them. There is no committed .wasm to run - it is a
# build artifact, and a fresh clone does not have one.
npx wat2wasm examples/ai_transaction_approval.wat -o /tmp/approval.wasm

ASTRIXA_AI_API_KEY=sk-... \
ASTRIXA_AI_BASE_URL=https://api.openai.com/v1 \
node runtime/run.js /tmp/approval.wasm
```

A configured provider never falls back to the local answers. If the call fails,
the program fails — a workflow must not approve a transaction on a verdict the
runtime invented and leave a transcript that looks like a real one. Under
`run_secure.js` a live call additionally needs `ASTRIXA_ALLOW_NETWORK=1`, since
reaching a hosted model is outbound network access. See
[docs/getting-started.md](docs/getting-started.md#where-ai-answers-come-from)
for the full set of variables.

### Browser Playground

`playground/` is a real playground: it runs the actual compiler, as WebAssembly,
inside the page.

```bash
npm install                          # wabt (to assemble .wat) and puppeteer-core (to test the playground)
./scripts/build_playground.sh
cd playground && python3 -m http.server 8731
# open http://127.0.0.1:8731/
```

Nothing is uploaded. Your program is compiled in the page, and the page
instantiates the resulting WebAssembly itself — the `classifier says` dropdown
lets you change the AI verdict and watch the decision follow it.

Deploying it is a static host: `playground/` is plain files, so GitHub Pages,
Netlify or any file server works with no build step. CI builds it on every run
and uploads the directory as an artifact, and `scripts/verify_playground.mjs`
drives the page in headless Chrome to check it.

This replaces `examples/playground.html`, which was removed. That file looked
like a working playground and was not: it counted lines and `fn`/`let` with
regular expressions and echoed `print()` literals, so it reported "Compilation
successful" on a program with a syntax error.

---

## More Examples

### AI Sentiment Analysis
```astrixa
fn main {
  print("[AI] Analyzing sentiment...")
  ai.generate("What is blockchain?")
  ai.classify("This is a positive review!")
}
```

### What the contract language will look like

Not yet implemented, and shown here so the intended shape is on the record
rather than implied. This program does **not** compile: there is no `U256`, no
`Address`, no `msg.sender`, and no string-keyed `state` map. Five examples that
get this far are in [`examples/wip/`](examples/wip/README.md), each with the
specific thing it is waiting on.

```astrixa
// Intended syntax - not implemented
contract SmartTransfer {
    state balances: map<Address, U256>

    fn transfer(to: Address, amount: U256, reason: string) {
        let sentiment = ai.sentiment(reason)
        if balances[tx.sender] < amount {
            panic("Insufficient balance")
        }
        balances[tx.sender] -= amount
        balances[to] += amount
    }
}
```

### Arrays and loops

This one compiles, and runs:

```astrixa
fn main {
    let xs = [0, 0, 0, 0, 0]
    for i in 0..5 {
        xs[i] = i * i
    }
    for i in 0..5 {
        if i == 3 {
            continue
        }
        println(xs[i])
    }
}
```

Arrays hold integers and do not nest. Indexing is bounds-checked: a negative
index, or one at or past the end, traps before the access happens. The allocator
never frees — see [STATUS_REFERENCE.md](docs/STATUS_REFERENCE.md) for the full
list of what the language does and does not do.

---

## Documentation

- [Introduction](docs/intro.md) — Language overview
- [Syntax Guide](design/syntax.md) — Language syntax
- [Type System](docs/TYPE_SYSTEM.md) — Type safety
- [Standard Library](docs/STDLIB_QUICKSTART.md) — Built-in functions
- [Examples](docs/EXAMPLES.md) — More examples
- [Documentation Index](docs/DOCUMENTATION_INDEX.md) — All documentation

---

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](docs/CONTRIBUTING.md) for guidelines.

---

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.

---

*ASTRIXA: An experimental language for secure, auditable AI-assisted workflows* | v0.2.0-dev | [GitHub](https://github.com/Podamekalajagadeesh/astrixa-lang)

