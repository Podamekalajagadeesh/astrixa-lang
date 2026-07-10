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

---

## Features

✅ **AI-native** — Built-in sentiment analysis, embeddings, classification (deterministic & safe)  
✅ **Web3-native** — Smart contracts, gas metering, blockchain primitives included  
✅ **WASM-based** — Compiles to WebAssembly, runs anywhere (browsers, servers, edge)  
✅ **Capability-secured** — Fine-grained permissions for filesystem, network, AI operations  
✅ **Memory-safe** — Type safety at compile time, no runtime errors  
✅ **Fast compilation** — Rust-powered compiler with optimized output  
✅ **Validated workflow** — Primary AI approval example covered by regression tests

---

## Status

⚠️ **ASTRIXA is in early alpha (v0.1.0). APIs may change. Not recommended for production use yet.**

| Component | Status |
|-----------|--------|
| Core Language | ✅ Working |
| WebAssembly Compiler | ✅ Working |
| Standard Library | ✅ Working |
| Smart Contracts | ✅ Proof-of-Concept (not audited) |
| Real LLM APIs | 🚧 Planned |

---

## How to Run

### First Milestones

1. Build the compiler and confirm the CLI is available.
2. Run the transaction-approval example to see the core workflow in action.
3. Read the introduction and examples guide for the broader context.

### Prerequisites
- **Rust 1.70+** — [Install Rust](https://rustup.rs/)
- **Node.js 16+** — [Install Node.js](https://nodejs.org/)
- **Git** — [Install Git](https://git-scm.com/)

### Build and Run (Local)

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
Transaction reason code: 1
Approval score: 90
Decision: APPROVE
```

### Quick Start (Browser Playground)

No installation needed — open `examples/playground.html` in your browser, write code, and click "Run" for instant feedback.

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

### Smart Contract with AI
```astrixa
contract SmartTransfer {
  state balances: map<Address, U256>
  
  fn transfer(to: Address, amount: U256, reason: string) {
    // AI: Analyze transaction reason
    let sentiment = ai.sentiment(reason)
    
    // Smart contract: Check balance
    if balances[tx.sender] < amount {
      panic("Insufficient balance")
    }
    
    // Only proceed if reason has positive sentiment
    if sentiment == "positive" {
      balances[tx.sender] -= amount
      balances[to] += amount
      print("Transfer approved and recorded!")
    }
  }
}
```

---

## Documentation

- [Introduction](docs/intro.md) — Language overview
- [Syntax Guide](design/syntax.md) — Language syntax
- [Type System](docs/TYPE_SYSTEM.md) — Type safety
- [Standard Library](docs/STDLIB_QUICKSTART.md) — Built-in functions
- [Examples](EXAMPLES.md) — More examples
- [Documentation Index](docs/DOCUMENTATION_INDEX.md) — All documentation

---

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](docs/CONTRIBUTING.md) for guidelines.

---

## License

Licensed under the MIT License. See [LICENSE](LICENSE) for details.

---

*ASTRIXA: One language for Web, Web3, and AI* | v0.1.0 | [GitHub](https://github.com/Podamekalajagadeesh/astrixa-lang)

