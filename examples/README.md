# ASTRIXA Examples

These examples are now centered on a single, practical mission: helping developers build secure, auditable AI-assisted workflows for Web3 applications.

## 🎯 Primary Example

### ai_transaction_approval.ax

This example shows a focused scenario: deciding whether a transaction should be approved based on an AI-style assessment of its reason.

**Compile:**
```bash
cd compiler
./target/release/astrixa ../examples/ai_transaction_approval.ax
```

**Run:**
```bash
cd /workspaces/astrixa-lang
node runtime/run.js examples/ai_transaction_approval.wasm
```

**Expected output:**
```text
Transaction reason code: 1
Approval score: 90
Decision: APPROVE
```

---

## 📋 What This Example Demonstrates

- Simple function-based decision logic
- Clear branching for approval and rejection
- A compact workflow that maps well to AI-assisted Web3 use cases
- A straightforward path for future expansion into real AI or blockchain integrations

---

## 🔧 Other Examples

The repository still contains the earlier examples for reference, but the recommended entry point is now the transaction approval example above.

---

## 🔧 Compilation Pipeline

All examples go through this pipeline:

```
Source Code (.ax)
    ↓
Lexer (Tokenization)
    ↓
Parser (AST)
    ↓
Type Checker (Verification)
    ↓
Lowering (AST → IR)
    ↓
Optimizer (IR passes)
    ↓
WASM Codegen (IR → WAT)
    ↓
WebAssembly Text Format (.wat)
```

---

## 📝 Next Steps

### For Language Learners
1. Start with **ai_transaction_approval.ax** - understand the primary mission-driven workflow
2. Review **hello.ax** - understand the basics
3. Explore **web3.ax** - see how the approach can expand into more blockchain-centric logic

### For Developers
1. Compile the primary example: `./target/release/astrixa examples/ai_transaction_approval.ax`
2. Inspect generated WASM: `examples/ai_transaction_approval.wat`
3. Run with Node.js: `node runtime/run.js examples/ai_transaction_approval.wasm`
4. Modify the example and re-compile to explore new behavior

### For Contributors
- See [../CONTRIBUTING.md](../CONTRIBUTING.md) for development setup
- Examples are tested in CI/CD pipeline
- New examples welcome! (Follow naming convention: `{feature}.ax`)

---

## 🐛 Troubleshooting

### Compilation Hangs
- Avoid block comments (`/* */`) - use `//` instead
- Type annotations in function parameters may cause issues
- Keep functions simple while language is in alpha

### Type Errors
- ASTRIXA has a strict type system
- Variables are type-checked at compile time
- All operations must have matching types

### WASM Errors
- The compiler generates valid WAT format
- Use `wat2wasm` to convert to binary: `wat2wasm file.wat -o file.wasm`
- Runtime issues usually indicate missing imports

---

## 📚 Resources

- **[Language Intro](../docs/intro.md)** - 10-minute introduction
- **[Type System](../docs/TYPE_SYSTEM.md)** - Type safety guarantees
- **[WASM Runtime](../docs/WASM_RUNTIME.md)** - Execution environment
- **[Complete Guide](../README.md)** - Full documentation

---

**Happy coding with ASTRIXA! 🚀**

All three examples compile ✅ and generate valid WebAssembly ✅.
They demonstrate ASTRIXA's core strengths: simplicity, safety, and versatility.
