# RFC 0004: Records and Field Access

- **Start Date:** 2026-09-29
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

Add a `struct` declaration, a `Name { field: value }` construction form, and
`base.field` for both reading and writing. A record is a fixed block of one
`i32` per field, allocated from the bump allocator the compiler already emits for
arrays, and a value of record type is a pointer to that block. This is the first
form in the language that groups named values, and it is a prerequisite for
`msg.sender` and for anything shaped like a contract.

## Motivation

The language has integers, arrays, and text, and no way to say "these integers
belong together". Four programs in `examples/wip/` are written as though it did.
`wallet_contract.ax` declares `let owner` and `let balance` as contract fields
and reads `msg.sender`; `smart_contract_token.ax` wants a `state` map keyed by
string. None of it parses, and the reason is not that the programs are wrong so
much as that there is no syntax to write them in.

The obstruction is narrow and worth stating precisely, because a previous version
of `docs/ROADMAP.md` overstated it. Field access is **necessary but not
sufficient**: implementing it alone would leave all four still uncompilable,
because `contract` is not a keyword and there is no declaration form that groups
fields and methods. So this RFC does field access and the declaration form
together, since a field is only meaningful once something can declare one.

### Examples of problems

- `msg.sender` is a read of a field on an ambient value, and there is no `msg`.
- A record returned from a function has no representation, so text and grouped
  data cannot cross a function boundary in any form.
- `state["balances"][msg.sender]` needs both a string-keyed map and a field read;
  neither exists.

## Guide-level Explanation

### Before

There is no way to group values. A program that wants a point writes two
parameters:

```astrixa
fn distance_squared(x1, y1, x2, y2) {
  let dx = x2 - x1
  let dy = y2 - y1
  return dx * dx + dy * dy
}

fn main {
  println(distance_squared(0, 0, 3, 4))
}
```

### After

```astrixa
struct Point {
  x: int,
  y: int
}

fn distance_squared(a: Point, b: Point) {
  let dx = b.x - a.x
  let dy = b.y - a.y
  return dx * dx + dy * dy
}

fn main {
  let p = Point { x: 0, y: 0 }
  let q = Point { x: 3, y: 4 }
  println(distance_squared(p, q))
}
```

Both print `25`.

### Declaring a record

```astrixa
struct Point {
  x: int,
  y: int
}
```

Every field **must** carry a type annotation. The language has no inference for a
field's type, and it cannot: the block is laid out at compile time, so the number
of slots per record has to be known before any value exists. A parameter's type
is inferred from its call sites because a parameter is one slot that arrives
whole; a field is a position in a block, and its offset is fixed by declaration
order.

Fields may be `int`, `float`, `bool`, `string`, `array`, or another record.
A field's own type is not inferred from the values given at construction.

### Constructing one

```astrixa
let p = Point { x: 3, y: 4 }
```

Named, not positional, and **every field must be given**. A missing field is an
error rather than a zero, because a silently zero field is the kind of value
that looks right and is not — the failure mode this language has been repeatedly
burned by. Order does not matter: `Point { y: 4, x: 3 }` is the same record.

Fields may be given in any order, and may be any expression, including a read of
another record's field:

```astrixa
let pair = Pair { first: p, second: Point { x: p.y, y: p.x } }
```

### Reading and writing

```astrixa
println(p.x)     // 3
p.y = 9          // assignment to a field
p.x = p.x + 1
```

## Reference-level Explanation

### Syntax

```
struct-decl := 'struct' identifier '{' field (',' field)* ','? '}'
field        := identifier ':' type

record-literal := identifier '{' identifier ':' expression (',' ...)* ','? '}'
field-read     := postfix '.' identifier
field-write    := postfix '.' identifier '=' expression
```

### The disambiguation, which is the whole parsing problem

`a.b` already means "call the function `b` in module `a`". The two readings are
separated by what follows the dot:

| Form | Reading |
|---|---|
| `a.b(` | module-qualified **call** (existing) |
| `a.b` | **field read** (new) |

This is safe because the language has no function types and no first-class
functions, so a field can never be called. If a language with function values
adopts this, the two readings collide and the rule has to be replaced.

A bare `a.b` with no parenthesis is currently a **syntax error** — `parse_call`
consumes the dot, reads the name, and then demands `(`. So field access occupies
a slot that provably held nothing.

Similarly, a record literal is an identifier followed by a brace, and a brace
alone is not enough. **`if ok { println(1) }` is an identifier followed by a
brace**, and so is `while ok { ... }` and `match x { ... }` — a condition is a
bare identifier and the block's brace follows it directly. An earlier draft of
this RFC claimed the slot was empty, and implementing it that way broke
`examples/ai_transaction_approval.ax`, whose `if approved { println(..) }` parsed
as a record literal. The literal therefore needs two more tokens:

| After the identifier | Reading |
|---|---|
| `{` then `(` — a call | a **block** |
| `{` then a name then `:` | a **record literal** |
| `{` then anything else | a **block** |

Nothing in this language can begin a block with `name:`, so the colon settles it.
The parser cannot do better than the shape: it has no list of declared records,
and a record may be declared after the literal that builds it, so it cannot ask
whether `Point` is a type. That check belongs to the type checker, which rejects
`Nope { x: 1 }` with "no record named 'Nope' is declared".

This costs the parser a two-token lookahead, which it did not have.

`struct` becomes a keyword. This is a **breaking change** for a program with a
variable named `struct`; none exists in this repository, and the language is
0.2.0-dev.

### Representation

A record is `n` consecutive 4-byte slots, allocated by the existing `__alloc`
helper. A value of record type is the address of the first slot, which is exactly
how `Type::Array` is represented today — an array is a pointer to a header
followed by elements, and a record is a pointer to slots with no header.

```
field 0   field 1   field 2
  0         4         8        <- offsets in bytes
  +---------+---------+---------+
  |    i32  |   i32   |   i32   |
  +---------+---------+---------+
  ^
  the value: an i32
```

Field `i` is `i32.load offset=4i`, and assignment is `i32.store offset=4i`. The
offset is a **constant**, resolved at compile time from the declaration, so a
field read is one load and no bounds arithmetic.

The offset is resolved statically rather than searched by name at runtime
because the declaration is available to the compiler. A language wanting
dynamic field names would need a slot holding an offset, and a way to get it.

No new host import is introduced, and no runtime changes. This is the main
practical argument for the representation: the allocator is already emitted for
any module that allocates, and the two Node runtimes, the playground, and every
test harness already grow memory for it.

### Reference semantics, and why

`let q = p` binds `q` to the **same** block. Writing through `q` is visible
through `p`:

```astrixa
let p = Point { x: 1, y: 2 }
let q = p
q.x = 99
println(p.x)   // 99
```

This is chosen for three reasons, and the drawbacks are real:

1. Arrays already behave this way. `Type::Array` is a pointer and `let b = a`
   aliases, so a language where arrays alias and records copy would have two
   rules for the same-looking thing.
2. The allocator has **no `free`**. A value copy is an allocation, so copying on
   every binding would leak in proportion to how often a record is passed. There
   is no way to free the original either.
3. It needs no copy instruction, and no runtime support for one.

The cost is aliasing: there is no ownership, no borrow checking, and nothing
stops a function from mutating a record it was handed. A program that wants
value semantics has to construct a new record, which is explicit and cheap:

```astrixa
let moved = Point { x: p.x + 1, y: p.y }
```

Freeing memory, and therefore ownership, is a separate problem that the
roadmap already lists under "freeing array memory". This RFC does not solve it
and does not pretend to.

### Type system

`Type` gains `Record(String)`, carrying the record's name. Two distinct
declarations with the same field layout are still different types, so this does
not become structural typing by accident.

A record value occupies one slot regardless of how many fields it has, so a
record can be returned from a function, passed as a parameter, and stored in a
local or an array element without any new calling-convention work. Its *fields*
still cannot be text, for the same reason an array's elements cannot: a field is
one slot, and a string is a `(ptr, len)` pair.

Checked at compile time:

- `Point { ... }` where `Point` is not a declared record — an error, not a call
  to an unknown function
- a field given twice, or a field the record does not declare
- a field the record declares but the literal omits
- a field whose value's type does not match the declared type
- `base.field` where `base` is not a record
- `base.field` where the record has no such field
- assignment to a field of a non-record

A field read is an rvalue; a field is not itself assignable
(`p.x.y = 1` is an error, though `p.x` may be read).

### Interaction with `match` and `panic`

None. A record type has no pattern form, so `match` cannot destructure one, and
there is no equality on records — `==` on two records compares two addresses,
which answers "is this the same block" and not "do these have equal fields". That
is stated rather than left to be discovered.

## Drawbacks

- **Reference semantics surprise.** `let q = p` is not a copy, and nothing in
  the syntax says so. Mitigation: a record is spelled with a constructor, so
  `Point { ... }` reads as a fresh value and `p` reads as a handle.
- **No ownership, no borrow checking.** A function can mutate anything it is
  given. This is a real gap and it is not closed by this RFC.
- **No `free`.** Every record allocation is permanent. A record built in a loop
  exhausts memory. Arrays have the same problem today, so this is not a new
  class of failure, but records make it easier to hit.
- **Fields cannot hold text.** One slot, and a string is two values. A record
  cannot hold a `string` field's *contents*; a `string` field holds a
  `(ptr, len)` pair the compiler will not synthesise, so string-typed fields are
  rejected until a representation exists. (See Unresolved Questions.)
- **Annotation is mandatory on every field.** More to write than an inferred
  language would need, and inconsistent with how a local's type is inferred.
- **`struct` becomes a reserved word.** A breaking change, for a language at
  0.2.0-dev with no program using the word.

## Alternatives

### Alternative 1: Arrays only, with a map from string to integer

Represent a record as an array of pairs and look fields up by name at runtime.
*Pros:* no new declaration form, no keyword, and it is a small step to the
string-keyed `state` that contracts want. *Cons:* every field access is a linear
scan, or a hash of the name — and it needs a string comparison in WebAssembly,
which the runtime would have to supply. The field name would live in memory at
runtime, making the module's data section larger and its output harder to read.
Rejected: the compiler knows the declaration, so a runtime search is work thrown
away.

### Alternative 2: Positional construction, `Point(3, 4)`

*Pros:* shorter, and closer to a function call, so it may parse with less new
syntax. *Cons:* `Point(3)` and `Point(3, 4)` differ by arity, so a missing field
is a runtime-shaped mistake; and field order becomes part of every call site's
meaning, so reordering a declaration silently changes behaviour. Rejected on the
missing-field behaviour, which is the same class of silent default this language
keeps refusing.

### Alternative 3: Value semantics, copying on every binding

*Pros:* no aliasing surprises. *Cons:* every binding allocates, and the allocator
has no `free`, so this leaks by construction. Rejected: it trades a correctness
gap for a resource leak, and the leak is certain while the gap is avoidable by
writing the constructor.

### Alternative 4: Build `contract` directly, with no `struct`

Declare `contract Wallet { let owner ... }` and treat that as the only grouping
form. *Pros:* one form rather than two, and it is what the examples are written
in. *Cons:* `contract` carries a whole set of commitments — state that persists,
`msg.sender`, events, and the restrictions in RFC 0003 — that cannot be delivered
honestly yet, since nothing emits EVM and there is no chain. Making `contract` the
only grouping form would mean no grouping at all until all of that exists.
Rejected: `contract` needs `struct` underneath it, and RFC 0003 assumes field
access that does not exist.

## Prior Art

- **Rust** — `struct` with named fields and reference semantics by default. The
  field-access syntax and the "a constructor is explicit" property are taken from
  here. Rust's ownership rules are not, and this RFC's reference semantics are
  strictly weaker.
- **Go** — named fields, `&` for reference, value semantics by default. Closer to
  the alternative this RFC rejected.
- **TypeScript** — structural typing, so two declarations with the same fields
  are interchangeable. Rejected here in favour of nominal types, because
  structural equivalence across separately declared records is a decision this
  language has not made.
- **Solidity** — `struct` with named fields, and `state` as a contract-level
  variable. The shape the contract examples are written in.

## Unresolved Questions

- **How does a `string` field work?** Resolved in two steps. RFC 0009 made a string
  one pointer rather than a `(ptr, len)` pair — so a field's one slot is exactly
  wide enough, and the second-slot option this question weighed is no longer on the
  table — but the refusal in the type checker survived it, rejecting something
  representable rather than something impossible. RFC 0010 removed that line, so
  `struct Token { text: string }` constructs, reads, compares and prints. What is
  left is `array<string>`: a field *declared* `array` is an array of integers, with
  no annotation for an array of anything else.
- **Are records ever freed?** Not without an allocator that can reuse memory.
- **Can a record type cross a module boundary?** Today a module function's
  parameter types are inferred from its call sites, and a record is one slot, so
  it should work. Not tested by this RFC.
- **Does `==` on two records mean address equality or field equality?** Address
  equality is what falls out; field equality is what a reader expects. Left
  explicit rather than unspecified.
- **Should a field be assignable, as in `p.x.y = 1`?** Declared not, for now.

## Future Possibilities

- `contract` as a declaration that groups records and functions, once there is
  something to persist and a target to persist it to
- Ambient values like `msg` and `tx`, which are records the host supplies
- String-keyed maps, which need the string-field question answered first
- Arrays of records, and a `for` loop over a record's fields
- Optional fields, and a way to express "no value" — which needs nullability,
  which this language does not have

## Implementation Plan

**Phase 1: Specification** — this RFC.

**Phase 2: Implementation**
- `Type::Record(String)`, and a record registry in the type checker
- AST: `Stmt::Struct`, `Expr::RecordLit`, `Expr::Field`, `Stmt::FieldAssign`
- Lexer: `struct` keyword
- Parser: declaration, literal, `.field` postfix, and an assignable field target
- Type checker: declaration registration, literal checking, field read and write
  typing, scope containment per record
- IR: `NewRecord { name, arity }`, `LoadField { offset }`, `StoreField { offset }`
- Lowering and codegen: reuse `__alloc`; `i32.load`/`i32.store` with a constant
  offset. The allocator is already emitted for any module that allocates, so it
  must join the "does this module allocate?" test.

**Phase 3: Testing**
- Construction, read, write, nested records, a record through a function
  parameter and a return value, an array of records
- Every rejection listed under Type system, each asserting on the message
- Field offsets asserted on **computed values**, not on validity: a module where
  every field read returned 0 would validate, and reading the WAT for `i32.const
  0` is the only way to notice
- The two-field case specifically, because a one-field record cannot tell a
  correct offset from a wrong one

**Phase 4: Documentation** — language reference, CHANGELOG, and reconciling
RFC 0003 with what exists.

**Estimated Effort:** Medium
**Target Release:** v0.3.0

## Backwards Compatibility

**Is this a breaking change?** Yes, in one respect: `struct` becomes a reserved
word. No program in this repository uses it as an identifier.

Nothing else changes. A module that declares no record compiles exactly as
before, and the allocator is still emitted only when a module allocates.

## Security Considerations

No new trust boundary. A field offset is a compile-time constant derived from a
declaration, so it cannot be out of range: a read of a field the record does not
declare is rejected before codegen. There is no dynamic field name, and therefore
no way to make a read land outside the block.

The absence of a `free` is a denial-of-service consideration rather than a
memory-safety one: a record allocated per loop iteration exhausts memory. This
is already true of arrays, and this RFC does not make it worse except by making
allocation easier to reach.

## Performance Considerations

Field read and write are a single `i32.load`/`i32.store` with a constant offset —
no comparison, no branch, no loop. Construction is one `__alloc` plus one store
per field, and `__alloc` is a bump: an add, a compare, and occasionally a
`memory.grow`.

Compile time is unaffected in any way worth measuring: a record declaration is a
map from field name to offset, built once.

Memory is the one cost. A record occupies 4 bytes per field, and is never freed.

## Tooling Impact

- **LSP** — needs document symbols for `struct` and completion for field names
  after a `.`. `lsp/` is textual and has no dependency on the compiler crate, so
  neither is type-aware; a `struct` will be picked up by the same pattern matching
  that already finds `fn` and `let`.
- **VS Code extension** — the TextMate grammar needs a `struct` rule.
- **Playground** — no change; it runs the real compiler.
- **CLI, package manager** — no change.

## Teaching

`struct` and `.` are close to universal, so the syntax needs no teaching. What is
worth saying is the one thing that is not conventional: **a record is a handle,
not a value.** `let q = p` does not copy. That belongs in the language reference
next to the constructor, and in the error message for the first aliasing bug a
user hits.

## References

- `rfcs/0003-smart-contract-subset.md` — assumes field access, `U256`, `Address`,
  `require` and `emit`, none of which exist. Needs reconciling with this.
- `docs/ROADMAP.md` — item 1, and the correction to it.
- `compiler/src/codegen/wasm.rs` — `emit_allocator`, the bump allocator reused
  here.
- `compiler/src/ir.rs` — the array instructions this mirrors.
