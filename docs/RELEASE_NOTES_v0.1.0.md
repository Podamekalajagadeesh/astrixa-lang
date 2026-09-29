# ASTRIXA v0.1.0 Release Notes

> **Historical.** This records what was claimed at v0.1.0 and is kept for the
> record. Some of the examples below were not true then either: `ai.sentiment` has
> never been a builtin — the AI builtins are `ai.generate`, `ai.embed` and
> `ai.classify` — and `tests/ai_test.ax` in the corpus was written from the
> documentation rather than from the compiler. For what exists, see
> **[AI_PRIMITIVES.md](AI_PRIMITIVES.md)** and
> **[STATUS_REFERENCE.md](STATUS_REFERENCE.md)**.

## Release Status

**v0.1.0 is locked. The next version is in development.**

❌ v0.1.0 will not gain features  
✅ v0.1.0 takes bug fixes only  
🚧 **v0.2.0-dev** is where new work lands

> **Corrected.** This file previously said v0.1.0 was "feature-frozen" and that
> all new work went to v0.2.0-dev, while the tree was still versioned 0.1.0 and
> had in fact been gaining features — `break`/`continue`, arrays, type
> annotations, and a `;` terminator. The freeze was a statement about intent that
> the version number never reflected, so it read as a rule being broken rather
> than as the plan it was.
>
> The crates are now versioned `0.2.0-dev`, which is what the freeze was already
> describing. See `CHANGELOG.md` under `[Unreleased]` for what is in it.

## 🎉 First Public Release

We're thrilled to announce the first public release of **ASTRIXA** - a modern programming language designed for Web, Web3, and AI development.

### What is ASTRIXA?

ASTRIXA is a programming language that lets you build:
- **Web applications** with a built-in HTTP framework
- **Smart contracts** for blockchain platforms
- **AI-powered features** with deterministic operations

All in one language, with familiar syntax and modern features.

## ✨ Highlights

### Core Language Working

```astrixa
// Design sketch - not implemented. `ai.sentiment` has never been a builtin.
fn main {
  print("Hello, ASTRIXA!")
  let sentiment = ai.classify("This is great!")  // Returns mock: one label
}
```

### WebAssembly Compilation

```bash
# Compile .ax to .wat, then assemble to .wasm
./compiler/target/release/astrixa examples/hello.ax
npx wat2wasm examples/hello.wat -o /tmp/hello.wasm

# Run anywhere with WASM support
node runtime/run.js /tmp/hello.wasm
```

### Smart Contract Support (Planned)

```astrixa
// Future syntax - not implemented in v0.1.0
contract Token {
    state balances: map<Address, U256>
    
    fn transfer(to: Address, amount: U256) {
        require(balances[tx.sender] >= amount, "Insufficient balance")
        balances[tx.sender] -= amount
        balances[to] += amount
    }
}
```

### Built-in AI Operations

```astrixa
// Design sketch - not implemented. `ai.sentiment` has never been a builtin, and
// `ai.classify` takes one argument, not a text and a label set.
let category = ai.classify("ASTRIXA is amazing!")  // one label
```

## 📦 What's Included

### Core Features
✅ Complete lexer, parser, and type checker  
✅ Intermediate representation (IR) generation  
✅ WebAssembly compilation for browser/server execution  
✅ Basic module system  
🚧 Gas metering framework (implemented but not active in v0.1.0)  

### Standard Library
✅ `std::io` - Basic input/output operations  
🚧 `std::ai` - AI operation stubs (mock implementations)  
🚧 `std::web3` - Web3 primitives (basic wallet support, mock operations)  
✅ `std::crypto` - Cryptographic utilities  
✅ `std::json` - JSON parsing  
🚧 `std::fs` - File system operations (capability-secured, limited implementation)  

### Developer Tools
🚧 VS Code extension (syntax highlighting, requires manual installation from source)  
🚧 Basic Language Server Protocol (LSP) support (requires manual VS Code configuration)  
🚧 Browser playground opens, but does not compile or execute (UI mock-up)  
✅ Getting started documentation  
✅ Example programs  

### Experimental/Partial
🚧 Bytecode interpreter (VM) - exists but not integrated into compilation  
🚧 CLI package manager - basic project creation (no dependency resolution)  
🚧 Smart contract execution - framework in place, not fully implemented  
🚧 Full LSP features - basic completion and diagnostics only  

## 🚀 Getting Started

### Install ASTRIXA

**Build from source (required for v0.1.0):**
```bash
git clone https://github.com/Podamekalajagadeesh/astrixa-lang.git
cd astrixa-lang/compiler
cargo build --release
```

### Your First Program

```bash
# Create a simple program
echo 'fn main { print("Hello, ASTRIXA!") }' > hello.ax

# Compile to WebAssembly
./compiler/target/release/astrixa hello.ax

# Run with the runtime
node runtime/run.js hello.wasm
```

**Expected output:**
```
🚀 ASTRIXA Runtime - Executing WASM
Hello, ASTRIXA!
✅ Program completed (exit code: 0)
```

### Create a Project

```bash
astrixa init my-project
cd my-project
# Edit main.ax
astrixa run main.ax
```

## 📚 Documentation

- **[Introduction](docs/intro.md)** - Learn ASTRIXA in 10 minutes
- **[Installation Guide](docs/installation.md)** - Detailed setup instructions
- **[Language Syntax](docs/language/syntax.md)** - Complete syntax reference
- **[Standard Library](docs/stdlib/web.md)** - API documentation
- **[Examples](examples/)** - Real-world code samples

## 🎮 Try the Playground

Experiment with ASTRIXA in your browser:  
👉 **[playground.astrixa.org](playground.html)**

No installation required!

## 🧪 Example: REST API in 5 Minutes

```astrixa
use std::web

let users = []

server {
    route GET "/api/users" {
        return json(users)
    }
    
    route POST "/api/users" {
        let user = request.body
        users.push(user)
        return json(user, 201)
    }
}

server.run(8080)
```

## 🌟 What Makes ASTRIXA Different?

| Feature | ASTRIXA | Traditional Approach |
|---------|---------|---------------------|
| **Full Stack** | ✅ One language | ❌ Multiple languages |
| **Web + Web3 + AI** | ✅ Native support | ❌ Need SDKs/libraries |
| **Smart Contracts** | ✅ Built-in | ❌ Separate language |
| **Type Safety** | ✅ Static types | ⚠️ Varies |
| **Gas Efficiency** | ✅ Optimized | ⚠️ Runtime overhead |

## 🎯 Use Cases

### Web Developers
Build APIs and web services with minimal boilerplate.

### Blockchain Developers
Write smart contracts without learning Solidity.

### Full-Stack Engineers
Use one language from frontend to blockchain.

### AI Researchers
Integrate deterministic AI operations in contracts.

## ⚠️ Known Limitations

This is an initial release (v0.1.0). Some features are planned but not yet implemented:

- ❌ Async/await (coming in v0.2)
- ❌ Try/catch error handling (coming in v0.2)
- ❌ Optional types (`T?`) (coming in v0.2)
- ❌ Remote package registry (coming soon)
- ❌ Multi-chain support beyond EVM (roadmap)

See [CHANGELOG.md](CHANGELOG.md) for full details.

## 🛠️ Technical Details

- **Written in**: Rust
- **License**: MIT
- **Platforms**: Linux, macOS, Windows
- **Architecture**: x86_64, aarch64

## 🤝 Contributing

We welcome contributions! See:
- [CONTRIBUTING.md](CONTRIBUTING.md) - How to contribute
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) - Community guidelines
- [GitHub Issues](https://github.com/Podamekalajagadeesh/astrixa-lang/issues) - Report bugs

## 🗺️ Roadmap

### v0.2.0 (Q1 2026)
- Async/await
- Error handling (try/catch)
- Optional and Result types
- Pattern matching

### v0.3.0 (Q2 2026)
- Remote package registry
- Multi-chain support (Solana)
- Enhanced LSP features
- Performance optimizations

See [ROADMAP.md](ROADMAP.md) for the complete roadmap.

## 💬 Community

- **GitHub Discussions**: [Join the conversation](https://github.com/Podamekalajagadeesh/astrixa-lang/discussions)
- **Issues**: [Report bugs](https://github.com/Podamekalajagadeesh/astrixa-lang/issues)
- **Documentation**: [Read the docs](docs/intro.md)

## 📢 Spread the Word

If you like ASTRIXA, please:
- ⭐ Star the repo on GitHub
- 🐦 Share on Twitter/X
- 📝 Write a blog post
- 💬 Tell your developer friends

## 🙏 Acknowledgments

Thank you to everyone who provided feedback, tested early versions, and contributed to making ASTRIXA possible.

---

**Get started now:**

```bash
curl -fsSL https://astrixa.org/install | sh
```

**Questions?** Open an issue or start a discussion on GitHub.

**Happy coding with ASTRIXA! 🚀**

---

*"One language for Web, Web3, and AI"*
