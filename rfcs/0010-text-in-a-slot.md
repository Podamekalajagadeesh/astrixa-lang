# RFC 0010: Text in a Slot — a Record Field and an Array Element

- **Start Date:** 2026-10-05
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

RFC 0009 made text one pointer. A record field is one slot and an array element is
one slot, so text is now *representable* in both — and neither accepts it. This RFC
closes that gap: it deletes the type checker's refusal of a `string` field, and it
gives an array an **element type**, so `a[0]` is typed by what is in `a` rather
than assumed to be an integer.

Both refusals cite a reason RFC 0009 deleted. The field's says "a field holds one
value, and text is a `(ptr, len)` pair"; the array's says "array elements must be
integers". After RFC 0009 a string is one `i32`, which is what a slot holds, so
these are lines in a type checker rather than properties of the machine — which is
exactly the position RFC 0009 recorded and did not fix.

One decision is carried here rather than inherited: **what `array` means once an
array can hold more than integers.** It means an array of integers, which is what
it has always meant. There is no `array<string>` to write, so a text array goes to
a parameter left unannotated, where the call sites say what arrives.

This is acceptance criterion 5 of RFC 0009: *"A record field and an array element
can each hold text, and the test runs."*

## Motivation

### What was refused, measured on 2026-10-05

Both transcripts are from the compiler as it stood the day this was written:

```text
$ astrixa field.ax                       # struct Tag { label: string } ...
TypeError in field.ax:1
field 'Tag.label' cannot be of type String: a field holds one value, and text is a (ptr, len) pair

$ astrixa arr.ax                         # let a = ["x", "y"]
TypeError in arr.ax:2
array elements must be integers
```

The first message argues from a representation that no longer exists. The second
one is shorter, and its claim — that an array holds integers — is a *typing* claim
that nothing re-examines: `infer_type_in` has `ExprKind::Index(_, _) => Type::Int`
with a comment saying an index reads an integer out of an array. That arm was
written when it was the only thing that could be in one.

After this change the first program compiles and prints the label, and so does the
second — `println(labels[0])` picks the text import because the element type says
to. What remains refused is a literal that mixes types, an array with nothing in
it, and text written where an array of integers is declared.

### Why it matters here specifically

Three places in this repository were waiting on it, each recorded as waiting rather
than assumed. All three now say the feature exists:

| Where | What it said | Now |
|---|---|---|
| `README.md`, status table | "Text in a field or array element — 🚧 Representable, not implemented" | ✅ Working |
| `docs/STATUS_REFERENCE.md` | "❌ A record field or an array element holding text — this one is now *possible* and is not implemented" | removed |
| `docs/ROADMAP.md`, "Not started" | "text in a field or an array element" | removed |

And one design document is blocked behind it rather than merely waiting: a
string-keyed `state` map for the contract subset needs *somewhere* to put a value
that is text, and RFC 0004's record is the substrate the roadmap names for ambient
values (`msg`, `tx`) — a record whose fields are all integers cannot carry an
address. What is left of that blocker is the map itself: lookup by key, which this
RFC does not add.

There is also a correctness argument independent of the feature. A field read and
an index read are both one `i32` on the stack, and lowering picks the host import
for `println` by asking what type the argument has (`print_host_import`). Text
reaching that decision as `Int` prints a pointer as a number; an integer reaching
it as `String` prints a number as text. Today the *array* half of that decision is
hardcoded to `Int`, so once an array can hold text the hardcoded arm becomes a way
to print the wrong thing from a program that compiled cleanly. Typing the index
before allowing the element is the order that avoids writing that bug first.

## Guide-level Explanation

**Before.** Text cannot be stored in a slot that is not a local.

```astrixa
// Refused: "a field holds one value, and text is a (ptr, len) pair"
struct Transfer {
    payee: string,
    memo: string
}

// Refused: "array elements must be integers"
let labels = ["approved", "held"]
```

**After.** A field is a slot, an element is a slot, and text is one pointer.

```astrixa
struct Transfer {
    payee: string,
    memo: string,
    amount: int
}

fn main {
    let t = Transfer { payee: "0xabc", memo: "payroll", amount: 90 }
    println(t.payee)                 // 0xabc
    t.memo = "rent"                  // a field of text can be reassigned

    let labels = ["approved", "held"]
    println(labels[0])               // approved
    labels[0] = "review"
    println(labels[0])               // review

    let verdict = ai.classify("routine payroll transfer")
    if verdict != labels[0] {
        println("held for review")
    }
}
```

Three rules a reader can hold on to:

1. **An array has one element type, and it comes from the array.** `["a", "b"]` is
   an array of text; `[1, 2]` is an array of integers; `[1, "two"]` is an error at
   the literal, where it is written. Reading `a[0]` gives back the element type, so
   `println(a[0])` prints it the way it was stored.
2. **`array` as a written type means an array of integers — it always did.** The
   annotation is not a promise about "an array of something"; it is the type every
   array in this language had for as long as the annotation has existed. A text
   array is therefore passed to a parameter left unannotated, where the call sites
   say what arrives, and passing one where `array` is written names both element
   types in the error.
3. **An array with nothing in it cannot be read.** `let a = []; a[0]` is refused,
   because a guess about what is in it is a guess about how it will be printed and
   compared. Write the elements, or annotate the local.

```astrixa
fn count(xs: array) {
    println(xs[0])      // integers: `array` is an array of integers
}
fn log(xs) {             // no annotation: the calls say what is in xs
    println(xs[0])
}

count([1, 2])            // ok
log(["a", "b"])          // pinned by this call, so the body compiles
```

```astrixa
fn classify(categories: array) { ... }
classify(["approved"])   // refused: expects Array of Int, got Array of String
```

## Reference-level Explanation

### 1. The field half is a deletion

The refusal is one block in `check_stmt`'s `StmtKind::Struct` arm, in
`typechecker.rs`, guarded by `ty.is_text()`. Everything around it already works,
and this was checked rather than assumed before writing it down:

- The field's declared type is in the record table from `collect_records`, and
  `ExprKind::Field` reads it out — `check_expr` and `infer_type_in` both return the
  declared type, so a `string` field reads back as `String` and nothing downstream
  has to be taught it.
- `IRInstr::StoreField`/`LoadField` emit `i32.store`/`i32.load`. A pointer is an
  `i32`; no codegen changes.
- `print_host_import` chooses the text import from that type, so `println(t.payee)`
  is correct without a new path.
- `types_agree(String, String)` holds for the literal and for a later assignment.

So the change is: delete the block, and replace `records.rs`'s
`a_field_cannot_hold_text` — which asserted the refusal — with tests that run the
program (`a_field_can_hold_text`, `a_text_field_can_be_reassigned`,
`a_text_field_holds_its_own_value_across_two_records`).

### 2. The array half is an element type

`Type::Array` becomes `Type::Array(Box<Type>)`. It is a change to one enum and the
sites that match it — the compiler's own type errors find the sites, as they did for
`HostString` in RFC 0009 — and none in the runtimes: a WebAssembly local and a slot
are untyped, so the representation does not change, only what the checker knows
about it.

**Where an element type comes from**

| Source | Element type |
|---|---|
| `let a = [1, 2]` | `Int`, from the items |
| `let a = ["x"]` | `String`, from the items |
| `let a = []` | unknown — there is nothing to read |
| annotation `array` | `Int` — see below |
| an unannotated parameter | whatever the call sites pass, through the existing `infer_param_types_from_calls` fixpoint, which today widens `Int` to `Array` and now widens it to the argument's actual `Array(elem)` |

**The annotation, decided.** `Type::from_name("array")` returns `Array(Int)`. Two
readings were available and both were implemented in turn; this is the one that
stands, for three measured reasons:

- `array` has meant "an array of integers" for as long as the annotation has
  existed, because that was the only thing an array could hold. A reader who writes
  `fn f(xs: array)` is describing an array of integers, not admitting ignorance.
- The other reading — the annotation means "an array, of nothing in particular" —
  made indexing it a compile error, which broke three tests that annotate a
  parameter and index it (`a_parameter_can_declare_its_type`,
  `a_local_can_declare_its_type`, `a_type_name_does_not_depend_on_its_capitalisation`
  in `execution.rs`). They are not obscure; they are the ordinary way the annotation
  is used.
- Refusing the index turned `array` from a useful annotation into one that cannot be
  read from, and the fix for *that* — leave the parameter unannotated — is advice
  against using a feature the language advertises.

The cost is the reverse case: a text array passed where `array` is written is now a
type error, where before every array was one type and it was accepted.
`examples/ai-tools-package/src/index.ax` declares `categories: array` and reads
`categories[0]`, which still reads integers exactly as it did; no file in this
repository passes a text array to an annotated parameter, because before this
change there were no text arrays to pass.

**What a literal may contain.** Exactly one element type, and that type is `Int` or
`String`. Everything else stays refused, with the reason it is refused:

```text
array elements must all be the same type: expected Int, found String   # [1, "two"]
array elements must be integers or text, found Array                    # [[1]]
array elements must be integers or text, found P                        # [P { x: 1 }]
```

Arrays of records are refused for scope, not for representation — an element is
one slot and a record is one address, so this is a second feature with its own
tests, and RFC 0004's "an array cannot hold records" is unchanged by this document.
Arrays of arrays are refused for the same reason `[[1]]` is refused today.

**Reading.** `ExprKind::Index` returns the base's element type. An unknown element
type is a compile error rather than a guess:

```text
cannot index this array: nothing has said what is in it. An empty literal has no
elements to infer from, and guessing would decide whether the value is printed and
compared as a number or as text
```

One way to get there: a literal with no elements. Guessing `Int` would reproduce
today's behaviour and make `println(a[0])` print a pointer as a number the moment a
text value is stored in an array built from `[]` elsewhere; guessing `String` would
do the mirror image to every integer array. Both are wrong in a way that compiles,
which is the class of failure this repository keeps refusing to ship.

**Writing.** `IndexAssign` checks its value against the element type, so
`xs[0] = "x"` on an array of integers is a type error (`array elements are Int,
given String`) and `xs[0] = "x"` on an array of text is not. An unknown element
type refuses here too, for the same reason.

**Checking.** `types_agree` stays exact everywhere except one case: an array whose
element type nothing has pinned agrees with an array of anything. That is what lets
an empty literal be written where an array is expected — `let a: array = []`, and
`fn log(xs: array)` called with `[]` — because there is no element type to disagree
with. Everything carrying an element type is compared exactly, so
`fn log(xs: array)` called with `["a"]` is the error above rather than a body that
prints a pointer as a number. The wildcard needs both sides to be arrays:
`takes_int([])` still says `expects Int, got Array`.

**Naming.** `type_to_readable_name` reports the element when it knows it:
`Array of Int`, `Array of String`, and `Array` for an empty literal — the only
array whose elements are unknown. The element matters: two arrays of *different*
elements meet in one message, and `expects Array, got Array` would say nothing
about which half was wrong. The function returns a `String` rather than
`&'static str` because the name is computed, and all of its uses are inside a
`format!`.

**`infer_type_in`** mirrors all of this without diagnostics: an index of a known
element type is that type, an index of an unknown one is `Int` — the check has
already refused that program, so lowering never sees it, and `Int` is what keeps
an unrelated consumer from choosing a text import.

### 3. What this does not unblock

Counted, in the style RFC 0008 and RFC 0009 both found worth copying:

- **None of the five examples in `examples/wip/`.** Each is blocked on a `contract`
  form, a string-keyed *map*, `U256`, or a module that does not exist. A map is not
  an array: it has lookup by key, which this does not add.
- **String-keyed maps.** Text can now be a value in a slot, which is what a map's
  *values* needed. The map — hashing, lookup, insertion — is unbuilt, and this RFC
  does not design it.
- **Arrays of records**, still refused, with a message that now names the element
  type it found rather than asserting that elements are integers.
- **Writing `array<string>`.** There is no syntax for an element type in an
  annotation, which is the whole reason a text array cannot be declared — a field of
  type `array` is an array of integers, and a parameter is written without an
  annotation instead. That is new syntax, it is not needed for anything in this
  repository, and RFC 0009's lesson about claiming what a change unblocks applies
  directly: it unblocks nothing here.
- **Concatenation.** `+` on text still needs an allocator that can free.

## Drawbacks

- **A text array where `array` is written is now refused.** Before this change
  every array was the same type, so `fn log(xs: array)` accepted `["a"]` and then
  typed `xs[0]` an integer — which is the bug this RFC exists to prevent, reached
  through a program that compiled. After, it is an error naming both element types.
  The measured blast radius in this repository is zero call sites: no text array
  could be written before, and `examples/ai-tools-package/src/index.ax` — the one
  file that declares `categories: array` — reads integers from it as it always did.
  The general cost is real: a written annotation is now a claim about elements, and
  a program that wants text in an annotated parameter has to leave it unannotated.
- **Element types are checked, not inferred, across a function boundary in the
  general case.** An unannotated parameter's element type comes from the call sites
  in the same file. A function that is exported and called from another module is
  checked without those call sites and keeps its default `Int` — which is the
  behaviour unannotated parameters already have for arrays, so nothing regresses, and
  a text array crossing a module boundary into an unannotated parameter and being
  indexed there is not something this RFC makes safe.
- **A second place where two arrays can disagree.** Two call sites passing arrays
  of different element types to one unannotated parameter is now a type error
  rather than nothing. That is the point of an element type, and it is also a
  program that compiled yesterday.
- **`Box<Type>` in an enum used in equality comparisons.** `Type` is compared with
  `==` in about a dozen places; every one of them now compares element types too,
  and a place that wants "is this an array" must ask a predicate instead.

## Alternatives

### Alternative 1: Keep the refusals and say so in the documentation

Leave both lines in place, and correct `README.md`, `ROADMAP.md` and
`STATUS_REFERENCE.md` to describe them as permanent.

**Rejected.** They are already documented as temporary, and the reason they give is
false: the representation exists. A documented lie about the machine is worse than
a missing feature, because the next person to read it designs around a wall that
is not there — which is precisely how the string-keyed map came to be listed as
blocked on representation rather than on being a map.

### Alternative 2: Type an index `Int`, as today, and allow text elements anyway

The smallest possible change: let `[1, "two"]` and `struct T { x: string }`
through, keep `ExprKind::Index => Type::Int`, and let the runtime discover it.

**Rejected.** `println(a[0])` for an array of text would select `println_int` and
print a pointer as a number, from a program the compiler called correct. This is
the exact failure mode RFC 0009 spent its acceptance criteria on — a module that
validates and prints the wrong thing — and it would be reintroduced on purpose.

### Alternative 3: Let `array` mean "an array, elements unknown", and refuse the index

The annotation stays honest about what it does not say: `fn f(xs: array)` accepts
any array, and `xs[0]` is refused because nothing pinned the element type.

**Implemented first, then rejected.** It is the design this document was drafted
with, and it was replaced after three tests in `execution.rs` failed — each one
annotating a parameter or a local and indexing it, which is what the annotation has
been for. Refusing the read makes `array` a type that describes a value nobody may
use, and the advice it forces ("leave the parameter unannotated") argues against a
feature the language advertises. `Array(Int)` says what those three tests already
believed, and leaves the refusal where it is still true: an array with nothing in
it.

### Alternative 4: An `array<string>` annotation, now

Give the element type a syntax so an annotated parameter can be indexed honestly
in both directions.

**Rejected for this RFC, not forever.** It is the right destination and the RFC
says so in *What this does not unblock*. It needs a grammar change, a type-annotation
change, the LSP's grammar, and a decision about whether `<` parses in annotation
position — all to fix a case that exists in exactly one file in this repository,
which is broken for another reason. The unannotated-parameter rule in this RFC is
the placeholder that makes that work a feature addition rather than a fix for a
hole this one opened.

### Alternative 5: A side table of element types keyed by variable name

Leave `Type::Array` alone and record "this local's elements are text" in a map
beside the symbol table.

**Rejected.** It is the same information in a second place, keyed by a name that
shadows across scopes, and `infer_type_in` — which lowering calls with only an
environment and a function name — would have to be given the table too. The type is
the one place the answer already has to live.

## Prior Art

- **Rust.** `[T; N]` and `Vec<T>` carry their element type; `&[i32]` is not
  `&[u8]`. An untyped container would push the question to every read, which is
  where this language's `println` import choice already sits.
- **Go.** `[]int` and `[]string` are distinct types, and indexing a slice returns
  its element type. Go's `interface{}` is the "unknown element" case, and reading
  it gives you `any`, which you then assert — the shape of this RFC's refusal with
  a runtime step Go has and this language does not.
- **WebAssembly.** Linear memory is bytes; every container is a convention over
  `i32`. The type is entirely the compiler's business here, which is why this is a
  type checker change and not a codegen one — the same reason RFC 0009's import
  table was the whole of its runtime change.

## Unresolved Questions

1. **Should an unannotated parameter that no call site pins keep reading as `Int`?**
   It does, because that is today's behaviour and the corpus depends on it: the
   default in `infer_param_types_from_calls` is `Int` for every parameter. A
   function that is never called in its own file therefore reads its parameter's
   elements as integers even if it is called with text elsewhere. The honest fix is
   cross-module inference, which does not exist.
2. **Does `[]` deserve an element type from context?** `let a: array = []` gets one
   from the annotation (`Array(Int)`); `let a = []` does not, and is refused when
   read. If `array<string>` arrives, both answer themselves.
3. **Should arrays of records come with this?** The representation is the same one
   slot, and the refusal is now a message rather than a wall. It is left out to
   keep this RFC one feature wide, and it should be its own change with its own
   tests for `ps[0].x`.

## Implementation Plan

Done in this order; the numbers are the steps that were carried out.

1. **Delete the field refusal** in `typechecker.rs`, and replace
   `records.rs::a_field_cannot_hold_text` with tests that construct, read, reassign
   and print a text field.
2. **`Type::Array(Box<Type>)`** — the enum, `from_name("array")`, `is_array()`, and
   every site that matches it. The compiler's own type errors find the sites, as
   they did for `HostString` in RFC 0009.
3. **Literal and index typing** in `check_expr` and `infer_type_in`, plus
   `IndexAssign`, plus `types_agree`'s one wildcard.
4. **The annotation decision** — `from_name` returned `Array(Unknown)` first, which
   is Alternative 3 above; three failures in `execution.rs` settled it as
   `Array(Int)`, and the doc comments written the other way were rewritten with it.
5. **Element-aware `type_to_readable_name`**, and the messages that name both
   element types.
6. **Tests that run**: a new `compiler/tests/text_in_slot.rs` covering the programs
   in *Guide-level Explanation* by running them, and the refusals by their messages.
7. **Docs**: `README.md`'s status row, `ROADMAP.md`'s two lists and its language
   paragraph, `STATUS_REFERENCE.md`'s three entries, `DOCUMENTATION_INDEX.md`, RFC
   0009's acceptance criterion 5, and RFC 0004's unresolved question.
8. **Re-derive the reasons that went stale.** `corpus.rs` records *why* a program
   does not compile, and `stdlib_test.ax`'s reason was an array of strings, which
   now compiles. Its reason was rewritten from the errors it still produces —
   `input`, `type` and `range` — rather than left to describe a program the file no
   longer is.
9. **Counts**: `docs_claims.rs` counts `#[test]` occurrences against the number in
   `ROADMAP.md`, so the status header is updated with the suite's new size.

## Backwards Compatibility

**Breaking, and narrow.** Two kinds of program change behaviour:

- One that is refused: a text array passed where `array` is annotated, an array
  literal that mixes element types in a way the old check did not reach, and — new
  to the error list — an index of an empty array. The first was a program that
  compiled and printed the wrong thing; the other two were reading a slot whose
  type nothing knew.
- One that starts working: anything holding text in a field or an element. No
  existing output changes; the corpus's 27 programs hold no text in a slot because
  they could not, and the one program whose recorded reason was an array of strings
  fails for three other reasons that were already there.

Nothing in the ABI moves. No import changes arity, no runtime changes, and no
generated `.wat` changes for a program that does not use the feature — the data
section and the allocator are untouched. `stdlib_test.ax`'s WAT does change, because
the literal that used to be an error is now a data-section string; the file still
does not compile.

## Security Considerations

- **No new capability surface.** A pointer in a field is read by the same
  instructions that read an integer, and the only new *consumers* are the text
  builtins, which already accept a pointer and already scan to the terminator.
- **A text field inherits RFC 0009's NUL rule.** A literal containing NUL is
  rejected at compile time; a field holding text cannot be truncated any more than
  a local can.
- **The unknown-element refusal is the safety-relevant half of this document.**
  The failure it prevents is a text pointer consumed by an integer path — printed
  as a number, compared numerically — in a program the compiler accepted. That is
  a wrong-answer bug in an approval workflow, which is the one bug class this
  language exists to not produce.

## Performance Considerations

None measurable. The element type is a compile-time `Box` in an enum; the generated
code for a field or an element is unchanged (`i32.store`/`i32.load` with the same
offset arithmetic). Type checking does one more comparison per literal and per
index, over a value already being walked.

## Tooling Impact

- **LSP**: calls `astrixa::pipeline`, so it picks the new diagnostics up with no
  change. `lsp/tests/differential.rs` runs the corpus in both directions, which is
  what catches a position or verdict disagreement.
- **Playground**: the compiler is compiled to WebAssembly for the page; no runtime
  import changes, so `scripts/verify_playground.mjs` needs no coordination.
- **VS Code grammar**: no keyword or builtin is added or removed. `array` is
  already a type name the grammar highlights.
- **`docs_claims.rs`**: counts the tests and checks them against `ROADMAP.md`'s
  status header — updated in step 9 of the implementation plan.
- **`docs_builtins.rs`**: reads every markdown file for calls to functions that do
  not exist, and skips `rfcs/`, where the target shape is recorded rather than
  claimed. This RFC adds no builtin.

## Teaching

The rule to teach is one sentence: **an array's element type comes from the array,
and reading an element gives back what was stored.** The second rule is the one a
reader will meet first — `array` means an array of integers — and the third is the
one that surprises: an empty literal has nothing to read.

`STATUS_REFERENCE.md` lost its *"❌ A record field or an array element holding
text"* entry and the *"Text in a field or an array element is representable — and
is not implemented"* clause under string-keyed maps. `README.md`'s status row moved
from 🚧 to ✅. `ROADMAP.md` lost the phrase from *Not started* and the sentence
under records that says a field cannot hold text — and its record paragraph gained
the element-type rule, because "a field is one slot" is now a fact about width
rather than a limitation.

## References

- `rfcs/0009-one-text-representation.md` — the representation this builds on, and
  whose acceptance criterion 5 this is
- `rfcs/0004-records-and-field-access.md` — the record's one-slot-per-field decision,
  and the unresolved question this answers
- `docs/ROADMAP.md` — items whose status this changes
- `compiler/tests/records.rs` — the refusal test this replaces
- `compiler/tests/execution.rs` — the three annotation tests that settled what
  `array` means
- `compiler/tests/text_in_slot.rs` — the programs above, run
- `compiler/tests/corpus.rs` — the recorded reason that had to be re-derived
