# AI-Native Primitives

The `ai.*` builtins are compiled to WebAssembly imports and answered by whichever
provider the runtime selects. There are **three** of them, and every other function
this file used to describe does not exist.

| Builtin | Current ABI v0 (observed) | Returns |
|---|---|---|
| `ai.generate(text)` | source arg: 1 text; WASM import: `ai_generate(i32)->i32` (NUL-terminated ptr) | generated text (ptr) |
| `ai.classify(text)` | source arg: 1 text; WASM import: `ai_classify(i32)->i32` | one label (ptr) |
| `ai.embed(text)` | source arg: 1 text; WASM import: `ai_embed(i32)->i32` | embedding as bracketed vector text (ptr) |

`ai.model(name)`, `ai.infer(model, text)` and `ai.tokenize(text)` are **compile
errors**:

```text
TypeError in app.ax:0
no function named 'ai.model'. It is neither a stdlib function nor one brought in by
an `import`; the stdlib modules are: ai, web3, fs, string
```

`stdlib/ai.ax` is a design sketch describing the wider API. It does not parse, and
`import "ai"` does not work — the AI functions are host builtins, not a module.

---

## Two things to know before writing any of this

**1. An AI result is text, and it can be held.** `ai.classify` returns one
pointer to a NUL-terminated buffer in host memory, and a string *literal* in your
program is one pointer too — the same shape, since RFC 0009 — so an answer can be
stored in a local, compared against a literal, passed to a function and printed.
A local holds one slot, and a slot holds a pointer.

So a decision is written directly from the value:

```astrixa
fn main {
  let base = 90
  let assessment = ai.classify("routine payroll transfer to a known payee")

  let flagged = 0
  if assessment != "positive" {
    flagged = 1
  }

  let score = base - flagged * 30
  println(assessment)
  println(score)
}
```

**2. Determinism depends on the environment, and the runtime tells you which.**
With no API key the answers are constants from the runtime process, so the same
input always produces the same output. With a key set, the same call goes to a
model and the output is neither deterministic nor offline. The runtime prints
which one answered *before* your program runs:

```
🧠 AI provider: mock (no ASTRIXA_AI_API_KEY set; answers are constants from this process)
```

That banner is the only reliable way to tell a real verdict from a constant in a
transcript.

---

## `ai.classify(text)`

Returns one label from `ASTRIXA_AI_CLASSIFY_LABELS`, which defaults to
`positive,negative,neutral`. An answer outside the configured set is an error, not
a silent pass-through — a verdict your program cannot interpret would otherwise
quietly take the other branch of a comparison.

```astrixa
// Change ASTRIXA_AI_MOCK_CLASSIFY, or point at a real provider, and the score
// below changes with it. That is the property worth testing.
fn should_approve(score) {
  if score > 75 {
    return 1
  }
  return 0
}

fn main {
  let assessment = ai.classify("routine payroll transfer to a known payee")
  let score = 90
  let flagged = 0
  if assessment != "positive" {
    flagged = 1
  }
  println(assessment)
  println(should_approve(score - flagged * 30))
}
```

## `ai.generate(text)`

Returns generated text. With no provider it echoes the prompt back through a
template, so it is still useful for testing the plumbing.

## `ai.embed(text)`

Returns a bracketed vector as text — `[0.1, 0.2, 0.3]`. It is text, not an array:
there is no array of numbers to index, because an array's elements are integers or
text and a float is neither. A real provider returns a real vector, which this
language still cannot hold.

---

## Where the answers come from

Set `ASTRIXA_AI_API_KEY` and the three builtins call an OpenAI-compatible
endpoint instead:

```bash
ASTRIXA_AI_API_KEY=sk-... \
ASTRIXA_AI_BASE_URL=https://api.openai.com/v1 \
node runtime/run.js program.wasm
```

| Variable | Default | Effect |
|---|---|---|
| `ASTRIXA_AI_API_KEY` | unset | unset ⇒ the local mock |
| `ASTRIXA_AI_BASE_URL` | `https://api.openai.com/v1` | any OpenAI-compatible endpoint |
| `ASTRIXA_AI_MODEL` | `gpt-4o-mini` | for `generate` |
| `ASTRIXA_AI_EMBED_MODEL` | `text-embedding-3-small` | for `embed` |
| `ASTRIXA_AI_CLASSIFY_LABELS` | `positive,negative,neutral` | an answer outside this set is an error |
| `ASTRIXA_AI_TIMEOUT_MS` | `15000` | |
| `ASTRIXA_AI_MOCK_CLASSIFY` | `positive` | the mock's verdict |
| `ASTRIXA_AI_MOCK_GENERATE` | quotes the prompt back | the mock's generated text |

**A configured provider never falls back to the local answers.** A transport
error, a non-2xx, or a body that is not JSON raises an error and the program
fails. A workflow must not approve a transaction on a verdict the runtime
invented and leave a transcript that looks like a real one.

Under `runtime/run_secure.js` a live call additionally needs
`ASTRIXA_ALLOW_NETWORK=1`, since reaching a hosted model is outbound network
access. That is checked per request, so a program without the capability fails at
the call that would have left the machine — and no decision is printed.

---

## Not implemented

- ❌ `ai.model`, `ai.infer`, `ai.tokenize`, `ai.sentiment`
- ❌ An `AIResult` type, a confidence score, or field access on a result
- ❌ `type(x)` — there is no reflection
- ❌ A local model without an OpenAI-compatible gateway (Ollama, llama.cpp)
- ❌ Streaming responses, fine-tuning, embeddings as numbers
- ❌ Multi-modal input

## M1 spec notes
- ABI/profile classification for these builtins is documented in [`../spec/host-abi-v0.md`](../spec/host-abi-v0.md) and [`../spec/capabilities-and-profiles.md`](../spec/capabilities-and-profiles.md).
- Mock mode is deterministic by local configuration; live mode is network/provider-dependent and not deterministic.

Gas costs were specified here once. There is no gas metering — it measured an
interpreter that has since been removed, and `GAS_MODEL.md` is kept as a
historical record.

---

## See also

- [Status reference](STATUS_REFERENCE.md) — the full builtin list
- [Runtime](../runtime/README.md) — providers, capabilities, environment
- [The primary example](../examples/ai_transaction_approval.ax) — a working
  program whose decision follows the classifier's answer
