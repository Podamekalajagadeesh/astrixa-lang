# RFC 0009: One Representation for Text

- **Start Date:** 2026-10-01
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

Compile every string literal as a NUL-terminated byte sequence, so that a string is
always one pointer — at rest, in a variable, in a parameter, and in a return value.
The `(ptr, len)` pair stops being a type and becomes a lowering detail: materialised
on the stack only for the host calls that want a length, and never stored.

This makes `let s = "hello"` legal, makes `fn f(m: string)` callable with a literal,
makes `fn f() -> string` return one, and lets text cross a module boundary. Those are
six programs that the compiler accepts, reports as a success, and whose modules no
assembler will load.

## Motivation

There are two representations of text in this compiler, and only one of them works.

`Type::HostString` is a pointer to a NUL-terminated buffer. It is what a host builtin
returns, it fits in a WebAssembly local, and `len` reads it correctly. `Type::String`
is a `(ptr, len)` pair of `i32`. It fits nowhere.

**A literal is the only value that actually produces a pair.** `LoadConstString` is
the sole instruction in the IR that leaves two values on the operand stack
(`codegen/wasm.rs`), and it is reached only from `ExprKind::String`. Everything else
— including every other producer of `Type::String` — leaves one. The type system
therefore asserts a width the machine does not deliver, and every consumer that
trusts the type picks an import expecting two values and supplies one.

The consequences, all measured rather than predicted, are in *What this fixes*.

### The two halves of the bug, which are not the same bug

**A consumer that takes one value and is told it has two.** Lowering chooses the
import from the argument's type: `print_host_import` sends `Int`/`Bool` and
`HostString` to one-value imports and everything else to the two-value `println_str`
(`lowering.rs:496`). So a value typed `String` arriving where one value lives
supplies one value to a two-value import:

```astrixa
let verdict = label()   // fn label() -> string
println(verdict)        // println_str takes (i32 i32); one value is supplied
```

**A producer that leaves two values where one is declared.** `return "approved"` in a
function declared `(result i32)` pushes a pointer and a length, and `return` takes the
*top* of the stack — so the function returns the length, and the pointer is discarded
with the frame. Extra values below a `return` are legal, which is why the module
validates in the cases where it validates at all.

**A literal stored in a slot, which is neither.** `local.set` pops one value, so the
slot received the length and the pointer stayed on the stack. The next string
operation read its pointer from whatever was still there:

```astrixa
let a = "one"
let b = "two"
println(a)      // printed "two"
```

This one used to be a documented limitation — "string locals do not survive a store"
— and was closed earlier today by refusing the store
(`compiler/tests/string_locals.rs`). **That refusal is a bandage, and this RFC
supersedes it.** With one representation there is nothing to refuse, and the check
should be deleted rather than left in place next to the feature that makes it
unnecessary.

## What this fixes

Six programs, each of which compiles, is reported as a success, and emits a module
that fails WebAssembly validation. The set was established by compiling each candidate
and validating the result, because a plausible list is not the same claim — one entry
in an earlier draft of this section was a program the type checker already refuses, and
one real case was missing:

| Program | Status |
|---|---|
| `s("hi")`, `fn s(m: string)` | invalid module |
| `println(f())`, `fn f() -> string` | invalid module |
| `keccak(f())`, `fn f() -> string` | invalid module |
| `panic(f())`, `fn f() -> string` | invalid module |
| `let v = f()`, `fn f() -> string` | invalid module |
| `f() == "x"`, `fn f() -> string` | invalid module |

Every one needs a `-> string` function of six instructions, or five for the parameter
case, so the inliner stays out of it. `opt/inline.rs` splices any function of five
instructions or fewer at the call site, which is why a small `f` produces a *valid*
module that happens to print the right thing — the test suite had been measuring the
inliner rather than the language.

**One adjacent program is already refused, and it is worth not confusing the two.**
`s(ai.classify("hi"))` with `fn s(m: string)` is a type error — a `string` annotation
is `Type::String` and `ai.classify` returns `Type::HostString`, and the checker
requires them to match. It is unreachable rather than miscompiled, and after this RFC
the annotation and the return type are the same type, so it becomes legal *and*
correct.

Also fixed, and cheap once the above is:

- `len("abc")` is a compile error today because a literal is a pair and `len` takes
  one pointer. It becomes `3`.
- A record field **can** hold text, and the check is still there. A field is one
  slot and a string is one pointer, so the representation the refusal cited is gone —
  but the refusal is a separate line in the type checker, and removing the
  representation does not remove the line. This was predicted here as a consequence
  and is not one; see *What implementation changed*. **RFC 0010 removed the line.**
- An array element, for the same reason, and with the same gap: `a[0]` is typed an
  integer, so text in an array needs a type-checker change as well as this one.
  **RFC 0010 made that change** — an index is typed by what the array holds.
- **Text crosses a module boundary**, which is `ROADMAP.md` item 2 and the reason a
  module can currently do arithmetic and nothing else. `stdlib/math.ax` and
  `stdlib/risk.ax` are integer-valued *because* a function could not return text.

## What this does not unblock

RFC 0008 claimed nine stdlib files and was wrong; it corrected itself in a section
titled *What this does not unblock*, and the correction is the most useful part of
that document. So this section comes first, and the numbers are counted, not
estimated.

**Zero of the five examples in `examples/wip/`.** Each is blocked on something this
does not supply:

| Example | What it actually waits on |
|---|---|
| `wallet_contract.ax` | a `contract` declaration form, `msg.sender` |
| `smart_contract_token.ax` | a `contract` form, a **string-keyed map**, `U256` |
| `contract_with_ai_advanced.ax` | a `contract` form, a string-keyed map, `emit`, `ai.model` |
| `defi_portfolio_demo.ax` | an `ai-tools` module that does not exist |
| `package_usage_example.ax` | `factorial`, `is_even`, `is_odd` in `math` |

**Zero of the `stdlib/*.ax` design sketches.** `export type X { }` in four, associated
functions in two, a tuple return in one, a `?:` in one. None of those is a
representation problem, and reading them as one is the mistake RFC 0008 documents.

**Two of the eight uncompilable corpus programs, partially.** `test_type_system.ax`
binds six string literals — which this fixes — but also writes `str1 + str2` and
`num + str`. Concatenation is a separate feature and stays refused, so the file
remains uncompilable and stays on the list. `stdlib_test.ax` wants an array of
strings *and* calls `input` with an argument, `type()` and `range()`, none of which
exist; it remains uncompilable.

**Nothing about smart contracts.** A string-keyed `state` map is a map. This RFC
removes a reason a map would have been hard and leaves the map itself unbuilt.

## Guide-level Explanation

**Before.** Text cannot be held.

```astrixa
// Refused: a literal is a pointer and a length, and a variable holds one value.
let greeting = "hello"

// Produces a module that does not load, and reports success.
fn announce(m: string) {
    println(m)
}
announce("hello")

fn verdict() -> string {
    return "approved"
}
println(verdict())
```

**After.** Text is a value.

```astrixa
let greeting = "hello"
println(greeting)
println(len(greeting))        // 5

fn announce(m: string) {
    println(m)
}
announce("hello")

fn verdict() -> string {
    return "approved"
}
println(verdict())            // approved

// And the thing a language for AI workflows is actually for:
let assessment = ai.classify("routine payroll transfer to a known payee")
if assessment != "positive" {
    println("held for review")
}
```

The last example already works today, and must keep working. It is the reason this
is a unification rather than a replacement: `ai.classify` returns a pointer today, and
after this change a literal is a pointer too, so there is one thing to reason about
instead of two.

## Reference-level Explanation

### The one change everything else follows from

`MemoryAllocator::allocate_string` lays literals end to end with no separator:

```rust
let ptr = self.offset;
let len = s.len();
self.offset += len;          // no room for a terminator
```

`"one"` at 0 and `"two"` at 3, adjacent. That is why a literal needs its length
carried alongside it — there is nothing in memory that says where it ends. Reserving
one more byte and emitting a trailing `\00` makes the address self-describing:

```rust
self.offset += len + 1;      // room for the terminator
```

and `get_data_section` emits `"\00"` after the escaped bytes. Everything after this is
consequence, not design.

### One value on the stack

`IRInstr::LoadConstString` currently emits `i32.const ptr` *and* `i32.const len`. It
emits the pointer only.

`Type::String` and `Type::HostString` then describe the same representation, so
`Type::HostString` is deleted. `Type::is_text` loses its second case, and the
twenty-four sites that mention one or the other — thirteen in the type checker, six in
the stdlib registry, three each in lowering and the type module — become one case.
This is the largest single edit in the change and it is mechanical; `stdlib.rs` already
has a test, `user_functions_are_never_host_strings`, asserting that a user function
never produces a host string, which becomes a test asserting the distinction is gone.

### The import table

Sixteen host imports currently take text as a `(ptr, len)` pair, and two more take it
as a single pointer. After this change there is one spelling. Counted from
`generate_import`:

| Import | Before | After |
|---|---|---|
| `print` / `println` | `print_str`/`println_str` `(i32 i32)` **or** `print_cstr`/`println_cstr` `(i32)` | one `(i32)` |
| `string_eq` | `(i32 i32 i32 i32)` | `(i32 i32)` |
| `panic` | `(i32 i32)` | `(i32)` |
| `hash`, `keccak`, `sha256` | `(i32 i32)` | `(i32)` |
| `ai_generate`, `ai_classify`, `ai_embed` | `(i32 i32)` | `(i32)` |
| `web3_sign`, `web3_keccak`, `web3_send` | `(i32 i32)` | `(i32)` |
| `fs_read`, `fs_delete` | `(i32 i32)` | `(i32)` |
| `fs_write` | `(i32 i32 i32 i32)` | `(i32 i32)` |
| `web3_verify` | `(i32 i32 i32 i32)` | unreachable either way — see below |

`string_eq` is the one with a real decision in it. It compares bytes, and two
NUL-terminated buffers are compared by scanning to the terminator — which the runtime
already does for `len` and for `print_cstr`. So it becomes a C-string comparison and
its `aLen !== bLen` short-circuit goes away, because the scan finds the end. Equality
of text is still equality of bytes, and a literal containing a NUL is refused at
compile time (below) so a buffer cannot be silently truncated mid-value.

`web3_verify` stays a compile error and the reason is unchanged — a message and a
signature are both strings, and the difficulty was never the *number* of arguments but
that no single signature accepted both. With one representation that objection
disappears, so this RFC must decide whether to implement it. **Recommendation: keep
it refused.** Verifying a signature is secp256k1 `ecrecover`, which JSON-RPC does not
expose, so there is nothing to call. The representation was never the blocker and
removing it does not unblock it.

### Both runtimes change

`runtime/run.js` and `runtime/run_secure.js` implement these imports in JavaScript,
and the playground has its own in-page copy in `playground/index.html`. All three take
a `(ptr, len)` pair today and all three become `(ptr)`. This is contained — they ship
in the repository — but it is the largest part of the diff and the part most likely to
be got wrong silently, because a runtime that reads one argument where two were
passed still *runs*.

`runtime/ai_provider.js` and `runtime/web3_provider.js` are unaffected: they are
called with text already resolved, not with raw pointers.

### `len` stops being a compile error on a literal

`len(ai.generate("x"))` works today because that is one pointer. `len("abc")` is
refused, with a message that says the length is already known at compile time — which
was true, and stops being the reason. It becomes an ordinary runtime call that returns
3. The cost is a host call where a constant would do, on an operation no hot path
performs.

## Drawbacks

- **A breaking ABI change.** Every text import changes arity. Anyone with a prebuilt
  runtime or a cached `.wasm` gets a module that will not instantiate. Both runtimes
  are in-repo and the `.wasm` files are gitignored, so the blast radius is this
  repository.
- **A literal's length is no longer a compile-time constant.** `len("abc")` becomes a
  call. Any future constant folding over string length loses its input.
- **Literals cannot contain NUL, and today they silently can.**
  `escape_wat_string` maps a NUL byte to `\00`, which in a WAT data string is a NUL
  again. Today the length is carried separately, so the bytes *after* an embedded NUL
  are still allocated, compared and printable — the value is strange, but nothing is
  silently shortened. After this change the NUL is the end of the value, so the same
  literal would quietly lose everything past it. This RFC therefore adds a check
  rejecting `\0` in a literal. It is a new check rather than a tightened existing one,
  which is worth stating plainly: the hazard is created by the fix, not inherited.
- **One byte per distinct literal** in the data section, and the heap base moves.
  Every generated `.wat` changes. They are not committed.
- **The single most dangerous class of bug in this change is a silent one.** A runtime
  reading one argument where two were passed does not crash; it reads adjacent memory.
  Every import change needs a test that asserts on *behaviour*, not on the module
  assembling.

## Alternatives

### Alternative 1: Refuse every remaining boundary

Add the four missing errors — a literal into a parameter, a `-> string` return, and so
on — and leave text unbindable. Five small predicates, no representation change, no
runtime change.

**Rejected.** It is strictly more work for a worse language: five places to add a
check, six to remove later, and the feature roadmap item 2 asks for stays unbuilt. It
also cannot fix the `fs_write`/`web3_verify` shapes, where the arity itself is wrong.
This was the plan an hour ago and measuring the six cases is what changed it.

### Alternative 2: Two slots per string local

Reserve consecutive slots for a bound string and teach the symbol table that a name
occupies two. `let s = "one"` then works with no codegen change at all.

**Rejected.** Local slots are positional and every `LoadLocal`/`StoreLocal` is computed
from an index, so a name that owns two slots breaks slot allocation, `infer_type_in`,
and every temporary lowering allocates. It is also invisible in the source: `s` would
be two machine words and nothing would say so.

### Alternative 3: A string header, like the array allocator

Allocate `(len, bytes)` on the heap, make the value the block's address, and copy on
assignment. This is what a real language does, and it is the principled answer — text
becomes a genuine value with a stable address, which is what a record field and an
array element actually need.

**Rejected *for now*, and this is the recommendation I am least sure of.** The array
allocator is a bump allocator with no `free`, so a string built in a loop would leak
until memory ran out. `Type::Record` carries the same defect and the roadmap lists
"freeing record and array memory" as unstarted. Adopting headers before the allocator
can free would trade a visible compile error for an invisible out-of-memory.

**This is the right destination**, and it should be reached by giving the allocator a
free list, not by avoiding it. If that work happens first, this RFC should be
rewritten as Alternative 3 and the NUL terminator becomes the temporary encoding it
was always meant to be.

### Alternative 4: Reference counting, or a collector

**Rejected.** The host owns the memory and the imports are synchronous; there is no
cooperative point to collect at, and a refcount needs a decrement on every path out of
scope, which a language without destructors has no hook for. It is also a much larger
change than the bug it would fix.

## Prior Art

- **WebAssembly MVP convention.** Strings in the embedding API are
  `(ptr, len)` pairs precisely *because* WebAssembly linear memory has no intrinsic
  string type. Wasmtime, Wasmer and V8 all take a pointer and a length, and all treat
  a NUL-terminated buffer as a separate, cheaper interface for C interop. This
  language is in the same position and has been paying for the pair without using it.
- **Rust.** `&str` is a fat pointer, `(ptr, len)`, which is the pair. `CStr` is a thin
  pointer to NUL-terminated bytes, and is what crosses the FFI boundary. The situation
  here is the mirror image: the thin pointer is what crosses, and the pair is what is
  internal.
- **Go, Java, JavaScript.** All make text a first-class value and pay for it with a
  heap and a collector. Rejected above for the reason given.

## Unresolved Questions

1. **Does a literal get interned across the module?** Today the allocator
   deduplicates by string, so two equal literals share an address. That stays, and it
   means `==` on two literals is a pointer comparison in principle. It is not
   implemented that way — `string_eq` still scans — and the question is whether to
   short-circuit it. Probably not; interning is an optimisation detail that should not
   be observable.
2. **What is the escape syntax for a literal?** `\n`, `\"` and `\\` are handled by
   `escape_wat_string`. A literal with a NUL needs a spelling, and this RFC only says
   it is rejected. Whether it is `\0`, `\u{0}` or unexpressible is open.
3. **Does `web3.verify` become implementable?** Recommended no, above. If a future
   runtime gains secp256k1, the representation objection is already gone and only the
   missing primitive remains.
4. **Should `Type::String` be renamed?** After this change there is one text type, and
   `String` is the honest name for it. Whether to also admit `text` as a spelling, for
   the same reason `int` ignores case, is open.

## Implementation Plan

1. **`MemoryAllocator`**: reserve `len + 1`, emit the terminator, add a check
   rejecting `\0` in a literal.
2. **`LoadConstString`**: emit the pointer only.
3. **Delete `Type::HostString`** and collapse `is_text`. Mechanical, and the compiler's
   own type errors will find the sites.
4. **Rewrite `print_host_import`** and `lower_text_operand`: one text import, and
   `string_eq` over two pointers.
5. **`generate_import`**: the table above.
6. **Both runtimes and the playground.** Every signature, plus `string_eq` as a
   C-string compare.
7. **Delete the store check** in `typechecker.rs` and the five error tests in
   `string_locals.rs`, replacing them with tests that the same programs work.
8. **Retire `KNOWN_OFFENDERS`**: the nine literal bindings become legal, so the
   `examples/wip` and corpus entries shrink. `test_type_system.ax` stays, for
   concatenation.

Steps 1–3 are the change; 4–6 are the consequence; 7 is the proof it worked.

## Acceptance criteria

Mechanical, in the style of `compiler/tests/return_annotations.rs`:

1. `compiler/tests/string_locals.rs` asserts the six programs in *What this fixes*
   compile, are valid, **and print the right thing when run** — through the real Node
   runtime, not by inspecting the module. The current tests assert only that a module
   assembles, which is how the invalid ones passed.
2. No `.wat` in the tree contains a two-argument text call. Asserted by scanning
   generated output for `print_str`, `println_str` and the four-argument
   `string_eq`.
3. `len("abc")` is `3`, and `len(ai.generate("x"))` still works.
4. Every text builtin in `stdlib.rs` is exercised with a literal *and* with a
   host-returned value, and both produce the same answer. This is the property that
   makes it one representation rather than two that usually agree.
5. A record field and an array element can each hold text, and the test runs.
   **Closed by RFC 0010**, which found the refusals still standing — the type
   checker's line, not the representation — and removed them with
   `compiler/tests/text_in_slot.rs`.
6. The full corpus runs with the same output it produces today. A representation change
   that alters a program's output is a bug, and this is the assertion that says so.
7. `KNOWN_OFFENDERS` in `string_locals.rs` is empty, or every entry names a reason
   that is not a representation problem.

## Backwards Compatibility

Breaking, and deliberately. Every text import changes arity, so a module compiled
before this will not run against a runtime after it. The mitigation is that both
runtimes and the compiler live in one repository and are released together, and that
the alternative — a compiler which emits text two different ways and reports success
either way — is not a stable thing to be compatible with.

Existing programs that compile today keep compiling and keep their output. Programs
that today compile *and* miscompile will start failing, which is the point; the five
in *What this fixes* are the whole list.

## Security Considerations

- **A buffer can no longer be silently truncated by an embedded NUL.** `escape_wat_string`
  emits `\00` for a NUL byte, so a literal containing one is stored with a NUL in it
  today. The pair means the bytes after it are still reachable, so today a literal with
  an embedded NUL is a value nothing can quite produce rather than a value that has
  been shortened. After this change the NUL terminates the value, and every byte after
  it becomes unreachable through the text builtins — silently. The NUL check in the
  implementation plan is a security requirement of this RFC, not a tidy-up, and any
  future escape syntax has to preserve it.
- **No new capability surface.** No import gains the ability to read memory it could
  not read: a pointer is a pointer, and the runtime already scans to the terminator
  for `len` and `print_cstr`.
- **`string_eq` loses its length short-circuit.** It compared lengths first, so a long
  string was never scanned against a short one. Comparing two NUL-terminated buffers
  finds each end first, which is the same bound — the scan is over the shorter of two
  C strings plus one. The existing implementation already guards against reading past
  the end of memory.
- **Nothing here touches the capability model.** `run_secure.js` gates the same
  operations on the same capabilities; only the calling convention changes.

## Performance Considerations

Strictly better, and the reasons are mechanical:

- A literal is one `i32.const` instead of two.
- `println` of a host string no longer needs a `len` call to materialise a pair before
  the print — `lower_text_operand` does exactly that today, storing the pointer to a
  temporary, calling `len`, and pushing both. After this change it is a single
  `i32.const`. This is the hot path for the AI builtins, which return host strings.
- One byte per distinct literal in the data section.

The cost is that `len` of a literal is a host call rather than a constant.

## Tooling Impact

- **The LSP** calls `astrixa::pipeline`, so it picks this up with no change. Its
  `differential.rs` runs the corpus, so any diagnostic disagreement shows up there.
- **The playground** carries its own runtime and must change in step, or every program
  in the page fails to instantiate. `scripts/verify_playground.mjs` drives it in
  headless Chrome in CI, which is the check.
- **The VS Code grammar** is unaffected; no keyword or builtin is added or removed.
- **`docs_builtins.rs`** checks every markdown file against `astrixa::stdlib`, and
  `docs_claims.rs` checks the test counts. Both will need the numbers updated, and
  both will say so if they are not.

## Teaching

This is the change that makes the language's own documentation true. `README.md`
carries a worked example that compares a classifier's verdict *inline* and explains
why in a comment — because there was no other way to write it. Afterwards the
explanation is a historical note rather than a constraint, and the example can be
written the way a reader would expect:

```astrixa
let assessment = ai.classify("routine payroll transfer to a known payee")
let score = 90
if assessment == "positive" {
    score = score + 10
}
```

`STATUS_REFERENCE.md` loses its "string locals are not general-purpose values"
paragraph, its `len`-on-a-literal entry, and the "text cannot cross a function
boundary" caveat under the module system — which is the caveat that made every
function in `stdlib/math.ax` integer-valued.

## What implementation changed

Three things the RFC did not predict, recorded because the RFC is the document a
reader will check and these are the places it was wrong.

**The insecure runtime was the easy half and the secure one was not.** Every text
import in `run.js` was a mechanical signature change. In `run_secure.js` the same
change removed the *only* bounds check on eleven text reads: the old code validated
`ptr + len <= buffer.byteLength` against a length the module supplied, and a NUL scan
is bounded by the buffer by construction — so the check had to be re-expressed
against the pointer rather than deleted, and a scripted edit that missed five
occurrences left them referencing a `len` that no longer existed. A program that
called `web3.keccak` failed at run time with `ReferenceError: len is not defined`,
which is the kind of failure that a passing unit test suite does not produce and a
running program does.

**Three hand-written test harnesses were the last place the old shape survived.**
`compiler/tests/execution.rs`, `compiler/tests/match_arms.rs` and
`compiler/tests/builtin_arity.rs` each build their own import table, and each was
still declaring `(ptr, len)`. `match_arms.rs` is the interesting one: it is where
the `-> string` return defect was pinned as a characterisation test, and it is the
last place that had not been converted, because the conversion had nothing to do with
`match`.

**One characterisation test paid off exactly as written.**
`a_text_arm_still_produces_a_module_that_does_not_validate` asserted that a `match`
arm whose body is text produced a module that would not load, and its comment said:
*"if this is now passing, the fix landed and this test should be replaced with one
asserting the module runs."* It was the only test in the repository that failed
because this RFC worked. It has been replaced, as instructed, with one that runs the
program.

**One prediction was wrong in the other direction, and it is the RFC's own claim
above.** Text in a record field or an array element was listed under *What this
fixes* as though the representation were the only thing in the way. It is not. A
field is one slot and a string is one pointer, so the argument the refusal made — "a
`(ptr, len)` pair is two values and a field is one" — is no longer true, and the
refusal survives anyway because it is a separate line in the type checker that
nobody was looking at. `a[0]` is likewise typed an integer.

Both are now *representable and unimplemented*, which is a different and better
position than *impossible*, and it is worth distinguishing: a representation gap
closes by changing what the machine can hold, and this one does not close by
changing what the machine can hold. The `Type::Record` doc comment still says a field
"cannot hold text", and it is now wrong for a reason nobody has fixed yet.

**RFC 0010 fixed both, and the prediction above was wrong in the way that matters:**
the second gap needed a design decision as well as a line — what an `array`
annotation means once an array can hold more than integers — and RFC 0010 made it
(`array` is an array of integers) rather than only deleting code. The `Type::Record`
doc comment now reads as this section says it should.

## References

- `docs/ROADMAP.md`, item 2, *Let text cross a function boundary*
- `compiler/tests/string_locals.rs` — the store check this supersedes, and the
  characterisation test for the inliner
- `docs/STATUS_REFERENCE.md` — the two-representations paragraph and the caveats it
  produces
- RFC 0004, on the record's one-slot-per-field decision this changes
- RFC 0008, on measuring what a syntax change unblocks before claiming it
