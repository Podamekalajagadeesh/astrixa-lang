# ASTRIXA Examples

Six examples here, all of which compile. Five more that would need features the
language does not have are quarantined in [`wip/`](wip/README.md).

---

## 🎯 Primary example

### ai_transaction_approval.ax

The flagship: decide whether a transaction should be approved, combining a
deterministic reason score with an AI classifier's verdict.

**Compile and run:**
```bash
./scripts/run_primary_example.sh
```

**Validate (compile + runtime + counterfactual + classifier checks):**
```bash
./scripts/validate_example.sh
```

Or by hand — the compiler emits WebAssembly *text*, so `wat2wasm` sits between
it and the runtime:
```bash
./compiler/target/release/astrixa examples/ai_transaction_approval.ax
npx wat2wasm examples/ai_transaction_approval.wat -o /tmp/approval.wasm
node runtime/run.js /tmp/approval.wasm
```

**Expected output:**
```text
🧠 AI provider: mock (no ASTRIXA_AI_API_KEY set; answers are constants from this process)

Workflow: AI-assisted transaction approval
Transaction reason code: 1
AI risk assessment: positive
Approval score: 90
Decision: APPROVE
```

The provider banner is the runtime telling you where the verdict came from. With
`ASTRIXA_AI_API_KEY` set, the same program calls a real model and that line says
so instead.

---

## 📋 Nothing here is a hardcoded transcript

Every number above is computed. Two inputs drive the result and both are visible
in the output:

- **`reason_code`** in `main` feeds the deterministic part. It is `1`. Change it
  to `2` and `analyze_reason` does not special-case that, so the score becomes
  `40`, falls under the `75` threshold, and the program prints
  `Decision: REJECT`.
- **`ai.classify`** returns the verdict, and the score is left alone only while
  that verdict is `"positive"`. Any other verdict costs 30 points. Run it with
  `ASTRIXA_AI_MOCK_CLASSIFY=suspicious` and a `90` becomes `60`, which is also
  a `REJECT`.

CI asserts both counterfactuals. A transcript comparison that could be satisfied
by a hardcoded answer would not catch either.

---

## 🔧 The other five

| File | Shows |
|---|---|
| `hello.ax` | Two `print` literals |
| `hello_runtime.ax` | `println(42)` — the simplest thing that runs |
| `ai.ax` | All three `ai.*` builtins, and the host-string `print` path |
| `main.ax` | `import "math"` and qualified module calls |
| `web3.ax` | Integer-only transfer logic with `panic` |

Two caveats on those, because reading them as demonstrations of more than they
are would be a mistake:

- **`ai.ax`** prints the classifier's verdict through the `*_cstr` import. The
  CI check on it is that the output is **text and not an address** — a host
  string is one pointer, and lowering picking the integer import would print
  `2048` instead of the verdict.
- **`web3.ax`** prints `[ACCOUNT] Alice: 750` and similar lines. Those are string
  **literals**. The balances the program computes are not the ones on screen, and
  the example asserts nothing. It demonstrates that the syntax parses, not that
  the accounting is right.

`main.ax` also shows that `import` resolves: `math.divide(10, 0)` returns `0`,
because the language has no way to express a trap.

---

## 🔧 Compilation pipeline

```
Source (.ax)
    ↓  lexer.rs
Tokens
    ↓  parser.rs
AST
    ↓  loader.rs        ← import resolves here, before type checking
    ↓  typechecker.rs
Typed AST
    ↓  lowering.rs      ← uses the checker's types
IR
    ↓  opt/             ← always on; there is no flag
    ↓  codegen/wasm.rs
WebAssembly text (.wat)
    ↓  wat2wasm
WebAssembly binary
```

Imports are resolved before type checking so that an imported function is
registered and inferred like any other; resolving afterwards would mean type
checking a call whose target does not exist yet.

---

## 📝 Where to start

1. **`ai_transaction_approval.ax`** — the mission-driven workflow, and every
   number in it is derived
2. **`hello.ax`** — the syntax basics
3. **`main.ax`** — what `import` buys you
4. **`web3.ax`** — what a limitation looks like in practice

Then change something and recompile. The point of these programs is that the
output follows.

---

## 📚 Resources

- **[Language status](../docs/STATUS_REFERENCE.md)** — what the language supports
- **[Introduction](../docs/intro.md)**
- **[Examples tour](../docs/EXAMPLES.md)**
- **[WASM runtime](../docs/WASM_RUNTIME.md)** — execution environment

---

## 🐛 Troubleshooting

**Compilation hangs**
Block comments (`/* */`) used to hang the compiler. They are fixed;
`compiler/tests/lexer_robustness.rs` has a regression test named after the
example that found it.

**A parse error mentions an unknown type**
The names that exist are `int`, `float`, `bool`, `string` and `array`, in any
capitalisation. `i64`, `u256` and `Address` are not among them.

**`Module 'x' not found in search paths`**
The error lists where it looked: beside the file being compiled, its `stdlib/`,
and up to three parent directories. Running from a different directory does not
change the result, but the file has to be in one of those.

**The program prints a small integer where you expected text**
That is a memory address. Almost always it means an `astrixa run` in the CLI,
whose embedded runner provides only the print forms, `len`, `string_eq`, `panic`
and the three `ai.*` functions. Use `node runtime/run.js` for the full host.

---

*Every one of the six compiles, and `compiler/tests/wat_validity.rs` checks that
the generated WebAssembly actually validates.*
