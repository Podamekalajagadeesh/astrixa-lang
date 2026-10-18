# RFC 0005: Finish the Operators the Documentation Already Promises

- **Start Date:** 2026-09-29
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

Add a unary minus, and let `==` and `!=` compare two booleans. Both are cases
where the language accepts a construct the documentation already implies and the
compiler then rejects: `-42` is arithmetic, and `flag == false` is a comparison
between two values of the same type.

## Motivation

Neither of these is a new capability. `+ - * / %` are documented as the
arithmetic operators and `-` is one of them, and `== !=` are documented as
comparisons. What is missing is the form those operators take in two positions a
person writes constantly.

The evidence is in the repository's own corpus. `compiler/tests/corpus.rs` runs
every program in `tests/` and records why each one does not compile. Four of the
nine recorded reasons are these two gaps:

| Program | What it needs |
|---|---|
| `test_step47_math.ax` | `abs(-42)`, `min(-5, 5)`, `max(-5, 5)` |
| `test_step47_stdlib.ax` | the same |
| `test_booleans.ax` | `if f == false` — one line |
| `test_all_core_features.ax` | the same |

A language in which you cannot write a negative number, and in which
`flag == false` is a type error, is not a language anyone writes arithmetic in.
This is `docs/ROADMAP.md` item 1, "make the language usable for real programs",
and it is the whole of what these four programs are blocked on.

It is worth being precise about why the ROADMAP did not name this earlier. It
listed objects, field access, wider integers and freeing memory — larger items —
while two of the most common things a program does were unavailable. The corpus
test is what made that visible: it is a list of reasons rather than an impression.

### The third thing, found while implementing the second

`==` on two booleans is only half a feature if the answer cannot be printed.
`println(t == true)` was rejected: *"'println' expects a string or int argument,
got Bool"*. So a program could compare two booleans in a condition and not
anywhere else.

This is in the RFC rather than done quietly, because it is a scope addition
decided after the fact and the record should say so. The argument for it is that
it is the same fact as the rest: a `true` is emitted as `i32.const 1`, so a `Bool`
is one `i32` and `print` already has an import that takes one. The argument
against is that it is a third change, and the process says to start small.

It is included because the alternative is a comparison operator that can only be
used where its answer is discarded, which is not a usable feature and would be the
subject of the next bug report.

## Guide-level Explanation

### Before

```astrixa
fn main {
  // Unexpected token 'Minus' in expression
  println(abs(-42))
  println(min(-5, 5))
}
```

```astrixa
fn main {
  let ready = true
  // '==' requires two Int operands or two text operands, got Bool and Bool
  if ready == false {
    println("not ready")
  }
}
```

### After

```astrixa
fn main {
  println(abs(-42))
  println(min(-5, 5))
  println(max(-5, 5))
}
```

```astrixa
fn main {
  let ready = true
  if ready == false {
    println("not ready")
  } else {
    println("ready")
  }
  // and the answer can be printed, which it could not before
  println(ready == false)
}
```

## Reference-level Explanation

### Syntax

```
unary      := '-' unary | primary
```

`unary` is a prefix position in the expression grammar, above `primary` and
therefore above every binary operator. Two consequences follow from that
placement, both of which are what a reader expects:

- `-a * b` is `(-a) * b`, and `-a + b` is `(-a) + b`. Unary binds tighter than
  any binary operator, as it does in every language with one. Since `*` and `+`
  are left-associative and `unary` is above them, precedence needs no new rule —
  it falls out of where the production sits.
- `-a * -b` parses, and is `(-a) * (-b)`. Without the recursive `unary` the
  right-hand side of a binary operator would have no way to start with a minus,
  which is the usual reason implementations leave this out.

The token is the existing `Token::Minus`. No new token and no new keyword.

**Not included:** unary plus, and bitwise or logical `not` as a prefix. `!` already
exists as a prefix operator, and `+42` is a spelling nobody needs. Adding them
would be two more things to keep honest for no use in this repository.

### Semantics

`-x` where `x` is an integer is `0 - x`, which is what `i32.sub` computes after
the zero is pushed. It is written that way rather than as a separate instruction
because there is nothing to save: the multiply and subtract instructions are the
same speed, and a separate `Negate` instruction would need codegen, an IR
variant, and a test for a one-line saving.

Negative integer literals are a separate question and are **not** in this RFC. The
lexer currently rejects a leading `-` on a number, so `-42` is a unary minus
applied to `42` rather than a negative literal. That is the right decomposition
and it is what the tests below assert: a value produced by a literal and a value
produced by negation are the same integer, and there is no separate constant pool
for negative numbers.

`==` and `!=` on two booleans compare the two flag values. A `true`/`false` is
already one `i32` of 1 or 0 — the compiler emits `i32.const 1` for `true` — so
`a == b` on booleans is `i32.eq` on the same stack it already produces. No
representation changes and no new instruction.

### Type system

`-x` is valid where `x` is `Int`. Anything else is an error naming the operand's
type, including a record: a record is one `i32` on the stack, so negating one
would silently negate an address, which is the worst possible reading of an
operator whose job is arithmetic.

`==` and `!=` accept two integers, two booleans, or two text operands. The
boolean case is the addition; the other two are unchanged.

`print` and `println` accept a boolean alongside an integer. It was rejected with
*"'println' expects a string or int argument, got Bool"*, which left `==` on two
booleans usable only where its answer is discarded. A `Bool` is one `i32` — the
compiler emits `i32.const 1` for `true` — and `print_int` already takes one, so
this is the import that matches the value the compiler has been producing all
along. It prints `1` or `0`, which is what the value is.

`==` on two records stays an error, and the reason is worth stating because it is
the same one every other type check here has: a record value is an address, so
`a == b` would answer "is this the same block" and a reader would take it for
"do these have equal fields". It compiles to something and means something
narrower than it looks like, which is how `web3.balance`'s silent truncation
became a bug worth a release.

## Drawbacks

- **`-x` is `0 - x`, so it allocates nothing and costs nothing, but it is not
  free** — one extra `i32.const` per negation in the instruction stream. A
  dedicated instruction would remove it and add an IR variant, a codegen case and
  a test. For a language with no optimiser worth the name, the two are the same
  speed and the first is four lines.
- **Two's complement makes `i32` overflow wrap rather than trap.** `-2147483648`
  negates to itself, and `abs(-2147483648)` is negative. This is the platform's
  behaviour rather than a decision made here, and it is a note rather than a fix;
  fixing it means deciding what arithmetic in this language does on overflow, which
  is a much larger question than either operator in this RFC.
- **The boolean comparison is asymmetric with the other operators.** `+ - * / %`
  have no boolean form, and `==` now does. That is because `+` on two booleans has
  no meaning and `==` on two booleans has an obvious one, so the asymmetry is in
  the operators rather than in the rule.
- **Nothing about this makes the language safe.** It makes two things spellable.

## Alternatives

### Alternative 1: Lex negative literals instead of adding unary minus

*Pros:* `-42` becomes one token; `abs(-42)` costs nothing. *Cons:* it does not
compose. `a - -b` and `-a * -b` would still be errors, so the grammar problem
would still be there behind a special case, and the failure would be less
predictable: `-x` would work only when `x` is a literal. Rejected: it moves the
difficulty rather than removing it, and leaves a language where `abs(-42)` works
and `abs(-x)` does not.

### Alternative 2: Leave the unary minus out and call `-42` a documentation error

*Pros:* zero code. *Cons:* the documentation is right and the compiler is wrong.
`min(-5, 5)` is a perfectly ordinary call, and the alternative is to teach
readers that negative numbers do not exist. Rejected.

### Alternative 3: Reject `==` on booleans and require `!flag`

*Pros:* keeps the operator table minimal; `if !ready` is arguably clearer than
`if ready == false`. *Cons:* `a == b` on two booleans is a question with an
answer, and refusing it is the same mistake as refusing string `+` — except
string `+` has no obvious answer and this does. Rejected.

### Alternative 4: Do this without an RFC

Recorded because it is what was on the table, not because it is good. The
process says new syntax goes through an RFC, and a unary operator is new
grammar. This document exists so that the rule is followed at a scale it can
survive: one short RFC for two small operators, implementation immediately after,
rather than a full review cycle for `-42`.

## Prior Art

- **Rust** — unary `-` on integers, and `==` on `bool`. Both are exactly this.
  Rust additionally makes `!` mean bitwise-not on integers and logical-not on
  booleans, which this language does not attempt.
- **Go** — unary `-` on numeric types; `==` is defined on booleans and is the
  idiomatic comparison.
- **JavaScript** — `-` is unary and numeric coercion is implicit, so `true - 1` is
  0. That is the behaviour this language explicitly does not have: no coercion,
  so `true - 1` is a type error here and would be 0 there.
- **Solidity** — unary minus on integers, and `bool` comparison with `==`. The
  closest language to this one's stated domain, and it agrees on both.

## Unresolved Questions

- Should `-` on a `float` be allowed? `Type::Float` exists and a `float`
  annotation parses, but arithmetic on floats is currently rejected outright, so
  there is nothing to negate yet. Left alone: making one operator work for a type
  whose other operators do not is worse than leaving both out.
- Should there be unary `!` for integers (bitwise not)? No use in this repository
  and no bitwise operators at all, so there would be nothing to build on.
- What should arithmetic do on overflow? Noted above, not addressed.

## Future Possibilities

- Unary `+`, if someone writes it and asks
- Bitwise operators, which would bring a reason for `!` on integers
- A `float` that supports arithmetic, and with it unary minus on floats

## Implementation Plan

**Phase 1: Specification** — this RFC.

**Phase 2: Implementation**
- Parser: a `parse_unary` above `parse_primary`, recursing on itself
- AST: `Expr::Neg(Box<Expr>)`
- Type checker: the operand must be `Int`; the result is `Int`
- IR: `LoadConstInt(0)`, the operand, `Sub` — no new instruction
- Type checker: `Eq`/`Ne` accept two booleans; `print`/`println` accept a boolean
- `corpus.rs`: four programs move from `Uncompilable` to `Output`, with
  expectations derived by hand from their sources

**Phase 3: Testing**
- `abs(-42)`, `min(-5, 5)`, `max(-5, 5)` — the corpus program's own cases
- Precedence: `-a * b` and `a * -b`, both signed wrong ways so a swapped
  precedence is visible in the answer
- `a - -b`, which needs the recursive `unary` to parse at all
- A negative value through a function parameter and a return, so negation is
  checked on a value rather than a constant
- `true == true`, `true == false`, and the same for `!=`, each printed
- `println(flag)` for a boolean, and `println(flag == true)`
- Every rejection: a float, a record, a string, a host string
- The corpus, which is the oracle for all four programs

**Phase 4: Documentation** — CHANGELOG, the language reference, and the ROADMAP's
list of what the corpus cannot yet compile.

**Estimated Effort:** Small
**Target Release:** v0.3.0

## Backwards Compatibility

**Is this a breaking change?** No.

`Token::Minus` in a prefix position was previously a syntax error, so no
accepted program changes meaning. `==` on two booleans was previously a type
error, so no accepted program becomes invalid.

There is one thing to check rather than assume: whether any program relied on
`a - -b` being rejected. None in this repository, and the corpus test would say.

## Security Considerations

None introduced. `-x` is a subtraction, `==` on two `i32` is a comparison, and
neither reaches a host function or a memory address that a program could not
already reach.

The one thing worth naming is the record case, and it is handled by refusing it:
a record is a pointer, so negating one would produce an address, and comparing
two would compare addresses. Both are rejected rather than allowed to mean
something narrower than they appear to.

## Performance Considerations

Unary minus is `i32.const 0` plus `i32.sub` where a dedicated instruction would
be one opcode. No measurable difference without an optimiser, and no host
function is involved either way.

Boolean comparison is the `i32.eq` the compiler already emits for integers, so
the cost is unchanged and no new import appears in the module.

Memory is unaffected.

## Tooling Impact

- **LSP** — `HoverProvider` and `CompletionProvider` work on text, so neither
  needs anything; but `lsp/tests/differential.rs` will now see these programs
  compile and will fail if the editor objects to them, which is the point.
- **VS Code extension** — the grammar highlights keywords and builtins by pattern.
  It currently lists `enum` and `const` as keywords, neither of which exists, and
  highlights `http_get`, `http_post`, `parse`, `stringify` and `spawn` as
  builtins, none of which exist. Corrected in the same release so the editor
  implies only what the language has.
- **Playground, CLI, package manager** — no change.

## Teaching

Nothing needs teaching: both forms are what a reader already expects from `-` and
`==`, which is the argument for the change. The one thing worth a sentence in the
language reference is that `==` on two records is an error, so nobody discovers it
by writing it.

## References

- `compiler/tests/corpus.rs` — the four programs and their recorded reasons
- `docs/ROADMAP.md` — item 1, and the 16 programs that compile
- `docs/STATUS_REFERENCE.md` — `true == true` recorded as a type error
