# Standard Library Quick Start

The standard library is **29 host builtins**, compiled to WebAssembly imports and
implemented in the runtime. There are no `.ax` modules to learn for them, and
`import` is not how you reach them — you call them.

There is one exception, described at the end.

---

## The whole list

**Core** — `print`, `println`, `panic`, `exit`, `input` (a stub that warns and
returns 0), `len`, `string_eq`

**Math** — `abs`, `pow`, `sqrt`, `min`, `max`, `rand`

**Time** — `time`, `sleep` (a no-op: a synchronous WASM import cannot block)

**Crypto** — `hash`, `sha256`, `keccak`

**AI** — `ai.generate`, `ai.classify`, `ai.embed`

**Web3** — `web3.wallet`, `web3.sign`, `web3.verify`, `web3.keccak`,
`web3.balance`, `web3.send`

**Filesystem** — `fs.read`, `fs.write`, `fs.delete`, under
`runtime/run_secure.js` only, and capability-gated

That is the entire surface. `input`, `format`, `read`, `write`, `exists`,
`parse`, `stringify`, `http_get`, `http_post`, `random_hex`, `generate_keypair`
and `list_dir` are all compile errors.

---

## The one thing to understand first

`print` and `println` are six host functions, not two:

| Call | Host import | For |
|---|---|---|
| `println("text")` | `println_str` | a string literal — `(ptr, len)` |
| `println(score)` | `println_int` | an integer — one value |
| `println(ai.classify("x"))` | `println_cstr` | a string the **host** returned |

The third case is the one that surprises people. A host function that returns
text writes into linear memory and hands back **one pointer**; a literal in your
program is a `(ptr, len)` **pair**. The compiler picks the right import from the
argument's type. When it picks wrong, the program prints a memory address instead
of the text — usually `2048`.

```astrixa
fn main {
  println("a literal")
  println(42)
  println(ai.classify("routine payroll transfer"))
}
```

Prints the text, the number, and the verdict. No conversion needed, and none
possible — you cannot store a host string in a `let` and use it later.

---

## A tour

### Numbers

```astrixa
fn main {
  println(abs(0 - 7))
  println(max(3, 9))
  println(min(3, 9))
  println(sqrt(16))
  println(pow(2, 10))
  println(7 % 3)
}
```

Prints `7 9 3 4 1024 1`. Arithmetic is `i32` throughout, and `1.5 + 1.5` is a type
error — floats parse but have almost nothing you can do with them.

Note `0 - 7` rather than `-7`. **There is no unary minus**: a literal may not
carry a sign, and `println(-7)` is a syntax error. Write the subtraction.

### Text

```astrixa
// The verdict is compared in place, because a host string does not fit in a
// local. This is the shape every AI-using program has.
fn main {
  let assessment = ai.classify("routine payroll transfer")
  if assessment != "positive" {
    println("flagged")
  } else {
    println("clear")
  }
}
```

There is no concatenation, no substring, no `split`, and no `len` on a literal —
the length is already known at compile time, and a literal is two values where
`len` takes one.

### Loops and arrays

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

Prints `0 1 4 16 25`, skipping `3`. Arrays hold integers and do not nest. Indices
are not bounds-checked, and the allocator never frees.

### Failing loudly

```astrixa
fn withdraw(balance, amount) {
  if balance < amount {
    panic("Insufficient balance")
  }
  return balance - amount
}

fn main {
  println(withdraw(100, 40))
  println(withdraw(20, 40))
}
```

`panic` aborts with its message. Note that `try`/`catch` parses but does not
work — control is never transferred out of a WASM call, so the catch body is
unreachable. Use a check like the one above.

### Modules

`import` is the only thing here that involves an `.ax` file:

```astrixa
import "math"

fn main {
  println(math.add(3, 4))
}
```

Both `import math` and `import "math"` work. An exported function is callable
qualified or bare; a plain `fn` stays private to its module. **Every function in
a module is integer-valued** — a function returns one `i32`, so text cannot cross
a module boundary. `stdlib/math.ax` and `stdlib/risk.ax` are the two that work.

---

## Two builtins whose names mislead

**`keccak` is not Keccak-256.** It returns SHA-256 and the runtime prints
`(using SHA256 approximation)` when it does. `sha256` is genuine. Ethereum
compatibility is not available.

**The `web3.*` functions are fixtures.** `web3.wallet()` returns a hardcoded
address, `web3.verify(...)` always returns `1`, `web3.balance(...)` returns 1 ETH
truncated to 32 bits. They exercise the calling convention; they do not reach a
chain. See [AI_PRIMITIVES.md](AI_PRIMITIVES.md) for the AI equivalents.

---

## Two runtimes, not one

`runtime/run.js` is open. `runtime/run_secure.js` is capability-gated and
defaults to `io.print` only. They are **not interchangeable**: `run.js` has no
`fs.*`, and `run_secure.js` has no legacy `print`/`println`.

```bash
npx wat2wasm program.wat -o /tmp/program.wasm
node runtime/run.js /tmp/program.wasm
```

---

## Not implemented

`io.read`, `json.parse`, `json.stringify`, `net.*`, and any HTTP server. The
files `stdlib/io.ax`, `stdlib/json.ax`, `stdlib/net.ax` and `stdlib/web.ax`
describe an intended API; none of them parses.

`astrixa run` provides a smaller host still — the six print forms, `len`,
`string_eq`, `panic` and the three `ai.*` functions — with `ai.classify`
hardcoded to `positive`. Use `node runtime/run.js` for anything real.

---

## See also

- [AI primitives](AI_PRIMITIVES.md)
- [Status reference](STATUS_REFERENCE.md) — the full feature list
- [Runtime](../runtime/README.md) — providers, capabilities, every environment variable
- [CLI reference](CLI_REFERENCE.md)
