# Introduction to ASTRIXA

**ASTRIXA is a practical language for building secure, auditable AI-assisted workflows in Web3 applications.**

The goal is not to add more language features for their own sake. The goal is to make a difficult class of software development simpler, safer, and more dependable.

In 10 minutes, you'll understand the main idea behind ASTRIXA.  
In 30 minutes, you'll be able to try a focused example.  
By the end, you'll have a clearer sense of whether it fits the kind of problem you want to solve.

## What is ASTRIXA?

ASTRIXA is a general-purpose language for teams that need to combine:

- **Web experiences** — Interfaces, APIs, and logic
- **Web3 decision-making** — Transaction checks and on-chain constraints
- **AI-assisted reasoning** — Deterministic approval or review flows

Instead of stitching together multiple tools for each layer, ASTRIXA aims to give you a coherent path for that workflow.

## Your First ASTRIXA Program

The primary problem Astrixa is focused on is this: developers need a clearer way to express secure, auditable AI-assisted decisions in Web3 workflows. A compact transaction-approval example is the best first step toward that goal.

Here is the focused transaction-approval workflow (`examples/ai_transaction_approval.ax`):

```astrixa
fn analyze_reason(reason_code) {
  if reason_code == 1 {
    return 90
  }
  return 40
}

fn apply_classifier_verdict(score, flagged) {
  if flagged == 0 {
    return score
  }
  return score - 30
}

fn should_approve(score) {
  if score > 75 {
    return true
  }
  return false
}

fn main {
  let reason_code = 1
  let assessment = ai.classify("routine payroll transfer to a known payee")

  let flagged = 0
  if assessment != "positive" {
    flagged = 1
  }

  let base_score = analyze_reason(reason_code)
  let score = apply_classifier_verdict(base_score, flagged)
  let approved = should_approve(score)

  println("Workflow: AI-assisted transaction approval")
  print("Transaction reason code: ")
  println(reason_code)
  print("AI risk assessment: ")
  println(assessment)
  print("Approval score: ")
  println(score)

  if approved {
    println("Decision: APPROVE")
  } else {
    println("Decision: REJECT")
  }
}
```

The score and decision are computed from inputs (`reason_code` and classifier verdict), not hardcoded output. Run it with `./scripts/run_primary_example.sh` and validate with `./scripts/validate_example.sh`.

For a full walkthrough, see [../examples/README.md](../examples/README.md). For rationale, see [STRATEGY.md](STRATEGY.md) and [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md).

## Why ASTRIXA?

### ✅ **Predictable**
Compiling the same source twice produces the same module, and most operations
have the same result every run. The exceptions are the two builtins `rand` and
`time`, which are deliberately nondeterministic — see
[STATUS_REFERENCE.md](STATUS_REFERENCE.md) for the exact list.

### ✅ **Safe**
Type-safe expressions and memory safety: every array access is bounds-checked,
and a mismatch between an annotation and what a body returns is a compile error
rather than a wrong value at runtime.

> **Not** built-in error handling. `try { } catch(e) { }` still parses, but the
> compiler now **rejects** it with a help line pointing at RFC 0011 §4.3 —
> control transfer into `catch` is unimplemented — and a `panic(...)` still
> ends the program. See [STATUS_REFERENCE.md](STATUS_REFERENCE.md).

### ✅ **Modern**
Blockchain primitives and AI operations built-in, with an `if`/`while`/`for`/
`match` core, first-class text and arrays, and records with named fields.

> **Not** async/await and not first-class JSON. Neither exists in the compiler.
> See [STATUS_REFERENCE.md](STATUS_REFERENCE.md).

### ✅ **Full Stack**
Write your frontend, backend, smart contracts, and AI models in the same language.

## Core Concepts

> **The examples in this section are a design sketch, not a working reference.**
> `async`/`await`, `contract`, `state`, `http.get` and `ai.sentiment` do not
> exist. What the language actually has is in
> **[README.md](../README.md)** and
> **[STATUS_REFERENCE.md](STATUS_REFERENCE.md)**. This section is kept as the
> record of the shape the language was described as having.
> `compiler/tests/docs_builtins.rs` fails on a file that shows a call to a
> function which does not exist.
>
> One thing here *did* land: a `-> type` return annotation is real syntax and is
> checked against the body (RFC 0008). `return` may also be written without a
> value, which leaves the function without handing one back.

### Variables & Types
```astrixa
let name = "Alice"           // String
let count: int = 42          // Integer
let price: float = 19.99     // Float
let active: bool = true      // Boolean
```

### Functions
```astrixa
fn greet(name: string) -> string {
    return "Hello, " + name
}

print(greet("World"))  // Hello, World
```

### Async Operations
```astrixa
async fn fetchData(url: string) -> string {
    let response = await http.get(url)
    return response.body
}
```

### Smart Contracts
```astrixa
contract Token {
    state balances: map<Address, U256>
    
    fn transfer(to: Address, amount: U256) {
        balances[tx.sender] -= amount
        balances[to] += amount
    }
}
```

### AI Operations
```astrixa
// Design sketch - not implemented. There is no `ai.sentiment`; see AI_PRIMITIVES.md
let text = "This product is amazing!"
let sentiment = ai.classify(text)  // one label, stored and compared like any text
```

## What Makes ASTRIXA Different?

| Feature | ASTRIXA | Other Languages |
|---------|---------|-----------------|
| **Web + Web3 + AI** | ✅ Native support | ❌ Need multiple tools |
| **One Language** | ✅ Full stack | ❌ Frontend/backend split |
| **Gas Efficiency** | ✅ Deterministic costs | ⚠️ Runtime overhead |
| **Type Safety** | ✅ Static + inferred | ⚠️ Optional or weak |
| **Learning Curve** | ✅ Familiar syntax | ⚠️ Varies widely |

## Who Should Use ASTRIXA?

✅ **Web developers** building modern applications  
✅ **Blockchain developers** creating smart contracts  
✅ **Full-stack engineers** tired of juggling languages  
✅ **AI researchers** needing deterministic ML operations  
✅ **Startups** wanting fast iteration without technical debt  

## What ASTRIXA is NOT

❌ **Not a "better X"** — We're not trying to replace Python, Rust, or JavaScript  
❌ **Not overhyped** — We make no exaggerated claims about performance  
❌ **Not feature-bloated** — We say "no" to complexity  

## Getting Started

Ready to write your first ASTRIXA program?

→ [Installation Guide](installation.md)  
→ [Language Syntax](language/syntax.md)  
→ [Standard Library](stdlib/web.md)  
→ [Examples](../examples/)  

## Philosophy

ASTRIXA is built on three principles:

1. **Simplicity** — Obvious code is better than clever code
2. **Safety** — Catch errors at compile time, not production
3. **Pragmatism** — Real problems need practical solutions

We believe a programming language should **get out of your way** and let you build.

---

**Next:** [Install ASTRIXA →](installation.md)
