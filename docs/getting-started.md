# 10-Minute Getting Started with ASTRIXA

Welcome! In 10 minutes, you'll have ASTRIXA running and understand its power for Web, Web3, and AI.

## What is ASTRIXA?

ASTRIXA is an experimental programming language for unified Web, Web3, and AI development. It compiles to WebAssembly, offering memory safety, deterministic execution, and native support for AI operations, smart contracts, and web servers—all in one language.

## Prerequisites

- **Rust 1.70+** (for the compiler)
- **Node.js 16+** (for the runtime)
- **Git**

Install Rust: [rustup.rs](https://rustup.rs/)  
Install Node.js: [nodejs.org](https://nodejs.org/)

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

3. Verify installation:
   ```bash
   ./compiler/target/release/astrixa --version
   ```
   Expected: `ASTRIXA Compiler v0.1.0`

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
node runtime/run.js hello.wasm
```
Output: `Hello, ASTRIXA!`

## AI Example

ASTRIXA has built-in AI primitives. Create `ai_demo.ax`:
```ax
fn main {
  print("[AI] Generating text...")
  let response = ai.generate("Explain ASTRIXA in one sentence")
  print(response)
  
  print("[AI] Classifying sentiment...")
  let sentiment = ai.classify("This is amazing!")
  print(sentiment)
}
```

Compile and run:
```bash
./compiler/target/release/astrixa ai_demo.ax
node runtime/run.js ai_demo.wasm
```
Output: AI-generated text and sentiment analysis.

## Web3 Example

Smart contracts are native. Create `contract.ax`:
```ax
contract Token {
  state balances: map<Address, U256>
  
  fn transfer(to: Address, amount: U256) {
    if balances[tx.sender] >= amount {
      balances[tx.sender] -= amount
      balances[to] += amount
      print("Transfer successful")
    }
  }
}
```

Compile and run:
```bash
./compiler/target/release/astrixa contract.ax
node runtime/run.js contract.wasm
```
This demonstrates blockchain primitives.

## Capabilities Example

ASTRIXA uses capabilities for security. Create `secure.ax`:
```ax
use std::fs

fn main {
  // This would require 'fs' capability at runtime
  let data = fs.read("data.txt")
  print(data)
}
```

Run with capabilities:
```bash
./compiler/target/release/astrixa secure.ax
node runtime/run_secure.js secure.wasm --cap fs
```
Without `--cap fs`, it fails—ensuring fine-grained permissions.

You're done! ASTRIXA unifies Web, Web3, and AI safely. Explore more in the docs.</content>
<parameter name="filePath">/workspaces/astrixa-lang/docs/getting-started.md