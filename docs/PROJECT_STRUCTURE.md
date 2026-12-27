# Project Structure

## Quick navigation

```
astrixa-lang/
│
├── README.md                     🎯 START HERE
├── compiler/                     ⚙️  Compiler (Rust)
├── astrixa-cli/                  📦 Project CLI (Rust)
├── runtime/                      🚀 Node.js runtimes (JavaScript)
├── lsp/                          💻 Language Server (Rust)
├── astrixa-vscode/               🎨 VS Code extension (TypeScript, source only)
├── playground/                   🌐 Browser playground
├── stdlib/                       📦 Standard library (Astrixa source)
├── examples/                     📚 Example programs (+ wip/ quarantine)
├── tests/                        🗂️  Scratch test programs — see the note below
├── docs/                         📖 Documentation
├── spec/                         📐 M1 specs (legacy ABI v0 baseline, non-normative string/memory draft)
├── rfcs/                         📝 Language change proposals
├── design/                       🏗️  Design notes
├── scripts/                      🛠️  Build and verification scripts
└── .github/workflows/ci.yml      ✅ The five CI jobs
```

`EXAMPLES.md` lives in `docs/`, not at the root.

---

## Where things actually are

### The compiler

**`/compiler`** — one pipeline, `pipeline::compile_to_wat`, used by the binary,
the CLI, the tests and the browser playground. Keeping it single was deliberate:
an earlier version had two hand-assembled pipelines, and the untyped one produced
modules that failed WebAssembly validation while reporting success.

- `lexer.rs`, `parser.rs` → AST (`ast.rs`)
- `loader.rs` → resolves `import`, inlines module functions
- `typechecker.rs` → `types.rs`
- `lowering.rs` → IR (`ir.rs`), using the checker's type information
- `opt/` → constant folding, dead-code elimination, inlining (always on)
- `codegen/wasm.rs` → WebAssembly **text**
- `stdlib.rs` → host-builtin registry/metadata (`STDLIB_FUNCTIONS`; category-specific counts are provisional pending automated parity checks; see `../spec/host-abi-v0.md`)
- `tests/*.rs` → integration tests; unit tests live in `src/` (counts change over time; use `cargo test`/CI for current totals)

The output is WAT, not binary. `wat2wasm` sits between the compiler and the
runtimes, and no `.wasm` is committed.

### The runtimes

**`/runtime`** — three files plus a test stub:
- `run.js` (623 lines) — open, 33 host imports
- `run_secure.js` (869 lines) — capability-gated; the default set is `io.print`
- `ai_provider.js` (372 lines) — the mock/live split
- `test_support/stub_openai.js` — an OpenAI-shaped server so CI can test the live
  path without a key

The two runtimes are **not** interchangeable: `run.js` has no `fs.*`, and
`run_secure.js` has no legacy `print`/`println`.

### The toolchain

**`/astrixa-cli`** — `new`, `init`, `build`, `check`, `run`, `clean`, `add`,
`remove`, `list`, `templates`. Wraps the same pipeline entry point. No package
registry, and `--version` is ignored because there is nothing to resolve it
against. See [CLI_REFERENCE.md](CLI_REFERENCE.md).

**`/lsp`** — `tower-lsp` over stdio. It depends on the compiler crate (`lsp/Cargo.toml`) and uses compiler/frontend analysis for diagnostics while also containing editor-oriented behavior; protocol/diagnostic tests run in CI (`lsp/tests/protocol.rs`, `lsp/tests/differential.rs`).

**`/astrixa-vscode`** — a genuine LSP client plus a TextMate grammar, ~420
lines. It has no `out/`, no `icon.png`, and **no CI job builds or tests it**, so
it is not known to work.

**`/playground`** — the real compiler, compiled to WebAssembly, running in the
page. Nothing is uploaded; the page assembles the WAT and instantiates the module
itself. `scripts/verify_playground.mjs` drives it in headless Chrome in CI.

### Libraries and examples

**`/stdlib`** — 11 `.ax` files, of which **2 parse**: `math.ax` and `risk.ax`.
The other nine open with a note saying they are design sketches written in syntax
the language does not have yet. Note that `ai.*`, `web3.*` and `fs.*` are *host
builtins*, not modules — `import "ai"` does not work, and `stdlib/ai.ax` is
irrelevant to them.

**`/examples`** — 6 programs, all compiling. **`/examples/wip`** — 5 programs
that need features that do not exist, each documented with what it is waiting
on. `compiler/tests/wat_validity.rs` holds the list and fails if it goes stale in
either direction.

**`/tests`** — 28 `.ax` files from an earlier stage of the project, **run by
nothing**. 16 compile, 12 do not, and several of those failures are language
regressions the corpus is silently documenting. The real tests are in
`compiler/tests/*.rs`.

---

## Component status

| Component | Status | Notes |
|-----------|--------|-------|
| Compiler | ✅ Working | Gated by 5 CI jobs |
| Runtimes | ✅ Working | Open + capability-gated |
| Stdlib | ✅ Partial | 43 compiler registry entries (provisional, category-specific; see `../spec/host-abi-v0.md`); 2 of 11 `.ax` modules parse |
| CLI | 🧪 Experimental | Exercised end to end in CI; no tests of its own |
| LSP | ✅ Working | Protocol-tested; compiler/frontend-assisted diagnostics plus editor-oriented behavior (not full compiler parity claimed) |
| Playground | ✅ Working | Headless-Chrome-verified in CI |
| VS Code extension | 🚧 Source only | No CI job builds or tests it |
| Contract language | 🚧 Not implemented | `contract` is a compile error |
| Gas metering | ❌ Removed | Measured an interpreter that was removed; [GAS_MODEL.md](GAS_MODEL.md) is historical |

---

## Where to look for a specific thing

| Question | File |
|---|---|
| What does the language support? | [STATUS_REFERENCE.md](STATUS_REFERENCE.md) |
| What is being worked on, and why this order? | [ROADMAP.md](ROADMAP.md) |
| How do I run a program? | [getting-started.md](getting-started.md) |
| What does the runtime provide? | [../runtime/README.md](../runtime/README.md) |
| What are the CLI commands? | [CLI_REFERENCE.md](CLI_REFERENCE.md) |
| What changed, and when? | [CHANGELOG.md](CHANGELOG.md) |
| Syntax reference | [language/syntax.md](language/syntax.md) |
| How lowering and codegen work | [WASM_CODEGEN.md](WASM_CODEGEN.md), [IR_AND_LOWERING.md](IR_AND_LOWERING.md) |
| Proposed language changes | [../rfcs/](../rfcs/) |

---

## Contributing

To add a language feature, `rfcs/RFC_PROCESS.md` applies — that is the process
every change to the language goes through. For everything else, see
[CONTRIBUTING.md](CONTRIBUTING.md).

When reporting an issue, include the output of `astrixa --version`, the full
error message, and a minimal program that reproduces it.
